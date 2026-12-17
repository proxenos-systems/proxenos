| Id | Date | Decision |
|---|---|---|
| rr-856-last-docs-1 | 2026-11-25 | Spent. Operator, on the four docs findings of #856's last scoped review: they are corrected now, in the one docs commit that files owed t9/88, rather than held as a second owed item; they are the guide's node-name paragraph, t9/45's back-reference to t9/74, a blank line in t9/61 and t9/61's Filed header. |
| rr-856-last-triage-1 | 2026-11-25 | Spent. Arbiter, ruled in part (the operator decided the rest): of #856's last scoped review (run 45751142889), no finding breaks behaviour that worked; its four code findings and the summary-only one in the shared Windows file primitive became one owed item, t9/88, with candidates for closing it and no code change; the operator had the four docs corrections made in the same docs commit as the filing, and no run is made for it. |
| rr-856-nolinks-limit-1 | 2026-11-25 | Operator: the rule rr-856-cert-triage-1 set for a new mesh key on a file system without hard links stands, the in-place path only for link errors that mean no hard links; what each platform does there is a stated limit in owed t9/61, with no code change and no run on another machine. [§](#rr-856-nolinks-limit-1--a-mesh-key-on-a-file-system-without-hard-links-stays-a-stated-limit) |
| rr-856-scoped-amend-1 | 2026-11-25 | Spent. Arbiter, adding to rr-856-scoped-triage-1 after a note the operator passed on: the node-name rewrite is proved by splices of the rewritten function, each caught by a named test, a pin added where none catches one; and owed t9/54, numbered on 2026-11-17 and never filed, is filed in this round's docs commit. |
| rr-856-key-sentence-1 | 2026-11-25 | Spent. Operator: approved the same clause, unchanged, where the file a failed step left is the new mesh key itself rather than a temp. |
| rr-856-scoped-answers-1 | 2026-11-25 | Spent. Operator, on the scoped review of #856's commits after its merge of main: both places where the mesh key's creation removes a file after a failed step name a failed removal with the clause approved for the join, the step's cause underneath; and one more scoped review of the new fix commits is the last round, after which only a finding that breaks behaviour is fixed in #856 and the rest become owed items. |
| rr-856-scoped-triage-1 | 2026-11-25 | Spent. Arbiter, ruled in part (the operator decided the rest): of the scoped review of #856's commits after its merge of main (run 45740634670), a temp already gone is not reported as left, and the pin for it restores its directory on any exit; the node-name rule is written once for daemon start and `proxd identity`; owed t9/74 cites t9/45; the guide's identity step names the override; and `proxd identity`'s look at the node-name pin before its lock is a stated limit in owed t9/61. |
| rr-856-f1-sentence-1 | 2026-11-25 | Spent. Operator: approved, with a next step added, the clause a join prints when removing its temp after a failed step fails too: it names the file that was left and says to delete it by hand. |
| rr-856-local-read-triage-1 | 2026-11-25 | Spent. Arbiter: of the local read of #856's first two fix-round commits (a separate reviewer session read them by sha, since the PR review's range could not hold them apart from the PR's merge of main), a failed removal after a failed write or link is named in the error at both sites (F1); the two gaps the read traced by hand in what the tests cover are not changed (F2, F3); and two rows pin that relay_selection can settle a relay mix (F4). |
| rr-856-fix4-eperm-1 | 2026-11-25 | Operator, replacing in part rr-856-fix4-libc-1 and rr-856-cert-triage-1's fix 4: on Linux, a link that fails with EPERM also takes the mesh key's in-place create-new, which still never replaces a key; Linux documents EPERM for a file system without hard links, as vfat is (read, not measured on a vfat mount); the extended pin gets one proof run on odin, with the error given by the test. [§](#rr-856-fix4-eperm-1--on-linux-eperm-from-the-link-also-makes-the-key-in-place) |
| rr-856-pass-call-1 | 2026-11-25 | Spent. Arbiter: after #856's record pass, eleven corrections narrow sentences of its record texts (the ledger fragment and owed t9/61, t9/68 and t9/74) to what the code and the record show, or make a status true, and the code comments that carried two of those claims are worded to match; no behaviour changes and no run is made. |
| rr-856-fix6-declined-1 | 2026-11-25 | Spent. Arbiter, replacing in part rr-856-cert-triage-1's fix 6: declined, the failure case was run and leave did not refuse; the behaviour is pinned instead. |
| rr-856-fix4-libc-1 | 2026-11-25 | Partly superseded by rr-856-fix4-eperm-1. Arbiter: proxenos-mesh takes the workspace `libc` dependency, unix-only and under its `mesh` feature, so the mesh key's in-place fallback is chosen by libc's own ENOTSUP and EOPNOTSUPP values rather than numbers copied by hand. [§](#rr-856-fix4-libc-1--the-mesh-keys-fallback-codes-come-from-libc) |
| rr-t974-scope-2 | 2026-11-18 | Operator: owed t9/74 (`evidence.mjs touched` does not read pins that only docs cite) is low and blocks nothing; owed t9/75 (a census of pins cited in closed docs) blocks the public release. [§](#rr-t974-scope-2--the-two-evidence-gaps-and-what-each-blocks) |
| rr-t974-scope-1 | 2026-11-18 | Spent. Arbiter: a census of the pins that closed docs cite, edited in merged work without a `Re-verified:` trailer, is warranted before the public release, as its own owed item (t9/75), apart from the tooling gap (t9/74). |
| rr-856-cert-triage-1 | 2026-11-18 | Partly superseded by rr-856-fix6-declined-1; rr-856-fix4-eperm-1. Arbiter: of #856's certified review's findings, 1, 3, 4, 6 and 9 are fixed in #856, 2 is a stated limit and 8 is declined; the five record-cited pins the PR's store-open edit touched are re-verified with fresh splices; owed t9/74 is filed, and t9/75 beside it. The operator approved 5 and 10. [§](#rr-856-cert-triage-1--the-certified-reviews-findings) |
| rr-exfat-custody-1 | 2026-11-17 | Operator: whether a state directory on a macOS exFAT mount without ownership passes the owner-only checks on every file becomes an owed item, with no change in #856; the item measures what a second account sees there, and then the operator picks refuse or warn. It is owed t9/54. [§](#rr-exfat-custody-1--the-exfat-custody-gap-is-measured-before-a-choice) |
| rr-856-round2-fixes-1 | 2026-11-17 | Operator: the findings of #856's third outside read are fixed, including two older-code changes (the daemon's key and config decoders accept only strict hex; lock files never follow a symlink, so a daemon whose daemon.lock is a symlink refuses to start), followed by one more outside round; after it, only findings a stranger's input or a plain mistake can reach are fixed, and crafted files in the owner-only folder are stated limits. [§](#rr-856-round2-fixes-1--strict-hex-no-follow-lock-files-and-crafted-files-as-limits) |
| rr-856-behaviours-1 | 2026-11-17 | Operator: two #856 behaviours are approved. Join, leave and a key-making identity refuse, changing nothing, when the state directory cannot be searched, rather than repairing it silently. A retried join prepares the directory before refusing as interrupted (item 8b), kept as a stated limit, rather than reading the join record first. [§](#rr-856-behaviours-1--refuse-on-an-unsearchable-state-directory-a-retried-join-prepares-it-first) |
| rr-856-guide-1 | 2026-11-17 | Arbiter: when `proxd leave` can prove nothing is the join's, it still names no file; the user guide says when leave names files and when it names none, and lists the files a join installs for the person to check before removing any. [§](#rr-856-guide-1--the-user-guide-says-when-leave-names-files) |
| rr-856-delta-scope-1 | 2026-11-17 | Operator: of the second outside read's findings on #856, those that need no race are fixed in #856; the races that need a program running as the seat's own user are a stated limit under one owed item (t9/61); one more outside read covers the new fixes only. Arbiter: the exFAT finding stays owed t9/54, and item 8b stays the ruled order as a stated limit. [§](#rr-856-delta-scope-1--races-by-a-program-of-the-seats-own-user-are-a-stated-limit) |
| rr-856-sr2a-1 | 2026-11-17 | Spent. Arbiter: the leave record-shape pin covers each half of its check on its own (a record with a short root, and one with a short endpoint, each refused by the shape sentence; a lone temp naming this machine with no root is kept), after a proof showed the pin held only the two halves together. Provisional pending the review round. |
| rr-localnet-invariant-1 | 2026-11-17 | Operator: on macOS, a Mac on a mesh with no relay also needs proxd's Local Network permission; the mesh invariant says so, and the guide and the printed Mac comment tell a person to choose Allow. [§](#rr-localnet-invariant-1--the-local-network-permission-in-the-mesh-invariant) |
| rr-join-j2-strings-3 | 2026-11-16 | Spent. Operator: approved, as written, the one line `proxd join` prints when it ignores a coordinator named in the join block because the snapshot signs no relay. |
| rr-join-j2-strings-2 | 2026-11-16 | Spent. Operator: approved the no-relay lines' strings delta as listed, the changed other-machines comment included. |
| rr-join-j2-lan-inv-1 | 2026-11-16 | Operator: the mesh invariant's LAN-discovery sentence no longer says the fleet never depends on it; a mesh with no relay does, unless its peer entries carry current direct hints. [§](#rr-join-j2-lan-inv-1--the-lan-discovery-sentence-in-the-mesh-invariant) |
| rr-join-j2-lan-1 | 2026-11-16 | Operator: for a mesh with no relay, `proxd join` also prints `lan_discovery = true`, with a Mac-only comment naming its cost to the Mac's own discovery. [§](#rr-join-j2-lan-1--lan-discovery-in-the-printed-no-relay-lines) |
| rr-join-j2-strings-1 | 2026-11-16 | Spent. Operator: approved the join base part's person-facing strings as listed before merge. |
| rr-join-j2-tooling-2 | 2026-11-16 | Operator: corrected wording for CLAUDE.md's Tooling sentence on `Store::open`: the join commands also take `daemon.lock`, after the early lock. [§](#rr-join-j2-tooling-2--the-tooling-sentence-corrected) |
| rr-join-j2-mjolnir-3 | 2026-11-15 | Spent. Operator: one more Windows test-machine run for the join base part (the first build of the join design: the daemon's join, leave and identity commands), for the splice and control of one Windows-only pin, on conditions: a new folder, the live seat untouched, the folder removed after, the batches read by the arbiter first. The proof ran and is recorded. |
| rr-j2-rig-5 | 2026-11-15 | Operator: the tests that start the daemon themselves also keep their state directory inside a temp dir of their own, at all seven sites. [§](#rr-j2-rig-5--the-tests-that-start-the-daemon-themselves) |
| rr-j2-rig-4 | 2026-11-15 | Operator: the shared test rig's state-directory change goes in at every call site, the live Linux sandbox test included, with that pin's proof re-run on the Linux test machine. [§](#rr-j2-rig-4--every-test-call-site) |
| rr-join-j2-mjolnir-1 | 2026-11-15 | Spent. Arbiter: recorded the operator's go to use the Windows test machine for one discrimination proof of the join base part (the first build of the join design: the daemon's join, leave and identity commands), on conditions: one scratch folder, the live seat untouched, the batches read first, a failed step returned before any changed command. The proof ran and is recorded. |
| rr-join-j2-identity-1 | 2026-11-15 | Arbiter: `identity` takes the early lock whenever it would write under the state directory; its read path uses a load-only loader, a second re-export. [§](#rr-join-j2-identity-1--when-identity-takes-the-early-lock) |
| rr-j2-rig-2 | 2026-11-15 | Arbiter: the test call sites that start a daemon on a temp dir of their own also move their state directory one level down, path-only. [§](#rr-j2-rig-2--the-remaining-test-call-sites) |
| rr-join-j2-startorder-1 | 2026-11-15 | Arbiter: past the early lock, daemon startup keeps its existing order; the state-directory preparation stays inside the store open. [§](#rr-join-j2-startorder-1--the-start-order-past-the-early-lock) |
| rr-join-j2-tooling-1 | 2026-11-15 | Operator: approved replacement wording for CLAUDE.md's Tooling sentence on `Store::open`, checked against the join base part (the first build of the join design: the daemon's join, leave and identity commands)'s landing commit. [§](#rr-join-j2-tooling-1--the-tooling-sentence-on-storeopen) |
| rr-j2-rig-1 | 2026-11-15 | Arbiter: the join base part (the first build of the join design: the daemon's join, leave and identity commands)'s PR moves the shared daemon test rig's state directory one level down, path-only. [§](#rr-j2-rig-1--the-shared-test-rigs-state-directory) |
| rr-j2-c5-1 | 2026-11-15 | Arbiter: the removers that leave the early lock file behind are fixed in one follow-up PR after the join base part (the first build of the join design: the daemon's join, leave and identity commands) merges; its PR description names them. [§](#rr-j2-c5-1--the-early-lock-file-and-the-removers) |
| rr-j2-mayedit-1 | 2026-11-15 | Arbiter: the join base part (the first build of the join design: the daemon's join, leave and identity commands) may add one re-export and change two texts in `proxenos-mesh`. [§](#rr-j2-mayedit-1--two-proxenos-mesh-edits) |
| rr-join-j2-idfile-1 | 2026-11-15 | Operator: the identity file lives under the state directory; its `.proxid` extension is provisional. [§](#rr-join-j2-idfile-1--the-identity-file) |
| rr-join-j2-block-1 | 2026-11-15 | Operator: the pasted join block is versioned, line-based text; files remain the other way in. [§](#rr-join-j2-block-1--the-pasted-join-block) |
| rr-join-j2-code-1 | 2026-11-15 | Operator: the join code is 8 characters from a versioned hash of the installed snapshot and the endpoint id. [§](#rr-join-j2-code-1--the-join-code) |
| rr-join-j2-plan-2 | 2026-11-15 | Arbiter: the join base part (the first build of the join design: the daemon's join, leave and identity commands)'s install record, printed config lines, `identity` lock rule, crate surface and strings review. [§](#rr-join-j2-plan-2--the-rest-of-the-join-base-plan) |
| rr-join-j2-plan-1 | 2026-11-15 | Operator: daemon startup and the join commands share one lock file beside the state directory, taken first. [§](#rr-join-j2-plan-1--the-early-lock) |

### rr-856-nolinks-limit-1 — a mesh key on a file system without hard links stays a stated limit

- **Date:** 2026-11-25
- **Decided by:** operator
- **Status:** in force
- **Question:** Creating a new mesh key uses a hard link. Where the file system has none, the key is written in place, and only for the link errors that mean exactly that. Does the rule change?
- **Decision:** No. What each platform does there is a stated limit in owed t9/61, each fact marked by how it is known. No code change and no run on another machine.
- **Why:** No state directory on such a file system is known or documented; a report of one reopens the question.
- **Supersedes:** none

### rr-856-fix4-eperm-1 — on Linux, EPERM from the link also makes the key in place

- **Date:** 2026-11-25
- **Decided by:** operator (the arbiter recommended it)
- **Status:** in force
- **Question:** #856's delta review (run 45715353894, its finding 5) found that Linux answers a hard
  link on vfat with EPERM, so since fix 4 a new mesh key on a Linux vfat state directory fails, where
  before fix 4 it was created in place. Should EPERM on Linux also take the in-place path, or is the
  regression kept as a stated limit?
- **Decision:** On Linux only, a link that fails with `libc::EPERM` also takes the in-place
  create-new, which never replaces a key. The in-place pin is extended to that code on Linux, and it
  gets one discrimination run on odin. Other unix targets keep ENOTSUP and EOPNOTSUPP only, and on
  Windows no link error takes the in-place path.
- **Why:** The recommendation's reasons: the change is narrow and keeps the never-replace property,
  where a stated limit would record a known regression on a supported file system.
- **Supersedes:** rr-856-fix4-libc-1 (in part: the codes compared on Linux); rr-856-cert-triage-1
  (in part: fix 4's codes on Linux and its stated vfat regression)

### rr-856-fix4-libc-1 — the mesh key's fallback codes come from libc

- **Date:** 2026-11-25
- **Decided by:** arbiter
- **Status:** partly superseded by rr-856-fix4-eperm-1
- **Question:** Fix 4 (rr-856-cert-triage-1) lets the mesh key be written in place only when the
  link error says the file system has no hard links, ENOTSUP or EOPNOTSUPP. Rust's standard error
  kinds do not map those two to one kind, and proxenos-mesh had no `libc` dependency. Should the
  crate take `libc`, or carry the numbers itself?
- **Decision:** proxenos-mesh takes `libc` from the workspace's dependencies, unix-only and under
  its `mesh` feature, and compares the link error with `libc::ENOTSUP` and `libc::EOPNOTSUPP`. The
  lock files change by that one edge only. Windows has no such code, so no link error there takes
  the in-place path.
- **Why:** An already-registered workspace dependency may be wired in, and libc's own values are
  right on every unix target, where numbers copied by hand could be wrong on a later target without
  anyone noticing.
- **Supersedes:** none

### rr-t974-scope-2 — the two evidence gaps and what each blocks

- **Date:** 2026-11-18
- **Decided by:** operator
- **Status:** in force
- **Question:** What do the two evidence-tooling items block?
- **Decision:** Owed t9/74, the check that does not read pins only docs cite, is low and blocks nothing. Owed t9/75, the census of pins cited in closed docs, blocks the public release.
- **Why:** The operator accepted the arbiter's recommendations.
- **Supersedes:** none

### rr-856-cert-triage-1 — the certified review's findings

- **Date:** 2026-11-18
- **Decided by:** arbiter (findings 5 and 10: the operator approved them)
- **Status:** partly superseded by rr-856-fix6-declined-1; rr-856-fix4-eperm-1
- **Question:** #856's certified review (run 44429356578, at `1ab6d57c`) returned ten findings. Which
  are fixed in #856, and how?
- **Decision:**
  - Fixed, one commit each, each pin run first against the unfixed code: 1 (a failed write removes the
    file it created); 3 (the mixed-relay check runs both ways, as rr-join-q1b-1 says); 4 (a new mesh key
    is written in place only when the file system has no hard links, ENOTSUP or EOPNOTSUPP; any other
    link error fails closed with its cause, and a possible regression on Linux vfat is stated beside
    t9/54); 6 (leave's ownership check verifies the installed snapshot under the recorded root with
    software-resident roots allowed, since it decides ownership, not use); 9 (the test trait with one
    implementer becomes a `match`, and S6a is re-run).
  - A stated limit: 2 (an I/O error between a trust file's link and its mark leaves what a crash there
    leaves); its text option is declined.
  - Declined: 8 (a duplicated hex decoder).
  - Re-verified with fresh splices, cited in `Re-verified:` trailers: W3, W30 and W45 of gortyn/phase-8's
    code-security review, its supervisor-root ordering pin, and the factors-directory pin of
    gortyn/owed/phase-7/01.
  - Owed t9/74: `evidence.mjs touched` does not read pins that only docs cite.
  - Owed t9/75 beside it (rr-t974-scope-1): a census, before the public release, of the pins closed docs
    cite.
  - The operator approved: 5 (`proxd identity` takes the node-name override, with a new refusal)
    and 10 (relays sorted by the config's entitlement settings, with changed printed text).
- **Why:** The stop rule (rr-856-round2-fixes-1). For 4, failing closed beats hiding a link error; for
  2, leave already names the file and gives by-hand steps.
- **Supersedes:** none

### rr-exfat-custody-1 — the exFAT custody gap is measured before a choice

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** On a macOS exFAT mount without ownership the owner-only checks pass on every file. Is that fixed in the join work?
- **Decision:** No change there. It becomes an owed item (t9/54) that measures what a second account sees on such a mount, and then the operator picks refuse or warn.
- **Why:** The choice waits for the measurement.
- **Supersedes:** none

### rr-856-round2-fixes-1 — strict hex, no-follow lock files, and crafted files as limits

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The third outside read of the join work found defects, two of them in older code. Which are fixed, and where does fixing stop?
- **Decision:** All are fixed, with two changes of older behaviour: the daemon's key and config decoders accept only strict hex, and lock files never follow a symlink, so a daemon whose daemon.lock is a symlink refuses to start. One more outside round follows; after it, only findings that a stranger's input or a plain mistake can reach are fixed, and crafted files in the owner-only folder are stated limits.
- **Why:** The operator accepted the recommendation.
- **Supersedes:** none

### rr-856-behaviours-1 — refuse on an unsearchable state directory; a retried join prepares it first

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** What do join, leave and a key-making identity do when the state directory cannot be searched, and may a retried join change the directory before it refuses?
- **Decision:** They refuse and change nothing, where they silently reset the directory's mode before. A retried join does prepare the directory before refusing as interrupted; this is kept as a stated limit.
- **Why:** A running daemon cannot be ruled out without searching the directory, and the refusal names the file and the likely cause.
- **Supersedes:** none

### rr-856-guide-1 — the user guide says when leave names files

- **Date:** 2026-11-17
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A person whose transport key is missing or replaced is refused by leave, which then names no file, and by join, for the old record. Does the behaviour change?
- **Decision:** No. When leave cannot prove anything is the join's it still names no file. The user guide says when it names files and when it names none, and lists the files a join installs, for the person to check before removing any.
- **Why:** A list in the refusal would name files that leave has not proved are the join's.
- **Supersedes:** none

### rr-856-delta-scope-1 — races by a program of the seat's own user are a stated limit

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The second outside read of the join work found defects, some of which need a race by a program running as the seat's own user. Are those fixed?
- **Decision:** Findings that need no race are fixed. The races are a stated limit under owed t9/61. One more outside read covers the new fixes only. The arbiter adds: the exFAT finding stays owed t9/54, and a retried join still prepares the state directory before it refuses (item 8b), as ruled, and that is a stated limit.
- **Why:** The operator accepted the arbiter's recommendation.
- **Supersedes:** none

### rr-localnet-invariant-1 — the Local Network permission in the mesh invariant

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** A measurement on a Mac with stand-in programs, not proxd itself, found that a process
  started by launchd, as the daemon is, could not reach the local network without macOS's Local Network
  permission (mDNS and direct LAN traffic were refused, and proxd's own mDNS discovery code found no
  peer), and could with it. Should the mesh invariant's LAN sentence say that a Mac on a mesh with no
  relay depends on that permission, or should only the guide say it?
- **Decision:** The invariant says it: on macOS, a Mac on a mesh with no relay also needs proxd's
  Local Network permission; without it the Mac reaches no peer on the LAN; macOS asks for it, and a
  refusal is switched back on in System Settings. The guide and the printed Mac comment tell a person
  to choose Allow. The sentence as landed, after "`lan_discovery = true`": "on macOS that Mac also
  needs proxd's Local Network permission, without which it reaches no peer on the LAN, and macOS asks
  for it (a refusal is switched back on in System Settings → Privacy & Security → Local Network)."
  Nothing says that proxd's updates keep the permission: that was not measured.
- **Why:** The reason put to the operator: the fleet's dependence on an operating-system permission is
  a real dependency, and the sentence exists to name what a mesh with no relay depends on; left out,
  the next reader trusts `lan_discovery = true` alone. The operator gave none of their own.
- **Supersedes:** none (it extends rr-join-j2-lan-inv-1's sentence)

### rr-join-j2-lan-inv-1 — the LAN-discovery sentence in the mesh invariant

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants' mesh paragraph said the fleet never depends on LAN discovery because
  peers are found via the relay + coordinator. With `proxd join` serving a mesh with no relay, that
  is false as a general statement. What replaces it?
- **Decision:** The corrected sentence, approved by name, as written: "…admission-gated; a mesh
  with a relay never depends on it (peers are found via the relay + coordinator); a mesh with NO
  relay finds a peer only by it or by the `direct_hints` on that peer's `[[mesh.peers]]` entry,
  which hold only until that peer restarts (proxd binds no fixed port), so a Mac there with no
  current hints is not found until it sets `lan_discovery = true`."
- **Why:** The reason put to the operator: the sentence was false for a mesh with no relay, which
  the join now serves, and the replacement was checked against the code, by the builder's reading;
  nothing was run. The operator gave none of their own.
- **Supersedes:** none

### rr-join-j2-lan-1 — LAN discovery in the printed no-relay lines

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** On a mesh with no relay, a peer's address comes only from LAN discovery or from
  direct hints, and LAN discovery is off by default on macOS. By the builder's reading of the code,
  a Mac that pasted exactly the lines `proxd join` printed for that case would start and never
  reach its peers. Should the printed lines turn it on?
- **Decision:** Yes, as the builder recommended: in the no-relay case the printed lines include
  `lan_discovery = true` under `[mesh]` on every platform, with a comment on a Mac naming the cost
  to the Mac's own discovery, and the user guide says the same. The strings themselves were
  approved separately (rr-join-j2-strings-2), including one change the builder added beyond this
  decision: the comment for the other machines says a Mac among them needs the same line.
- **Why:** The reason the builder put to the operator: without it a Mac on a mesh with no relay is
  not found unless its peers hold current direct hints, and the cost to the Mac's own discovery is
  shown where the line is pasted. The operator gave none of their own.
- **Supersedes:** none

### rr-join-j2-tooling-2 — the Tooling sentence, corrected

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The wording approved under rr-join-j2-tooling-1 called
  `Store::open` the only taker of `daemon.lock`. The join base part's
  `join`, `leave` and a key-making `identity` take `daemon.lock` too, after
  the early lock, by design: a running daemon from an older build takes only
  `daemon.lock`, and this is how the commands refuse it. Which wording lands?
- **Decision:** The corrected wording, as written: "`Store::open` (and
  `Store::open_prepared`, its startup form) is the only migrations path;
  startup and every `proxd` subcommand that changes the state dir take the
  early lock beside the state dir first, then `daemon.lock` (tests:
  `tempfile::TempDir`); never bypass `SqliteAuditLog::open` (the genesis-hash
  check)." The build does not change. The arbiter's condition: every `proxd`
  subcommand that changes the state directory takes the early lock and then
  `daemon.lock`, checked against the landing commit; one that does not
  returns the sentence to the operator.
- **Why:** The reason the arbiter put to the operator: the earlier wording
  was not true of the code, and correcting the sentence keeps the refusal of
  an older running daemon, which changing the code to fit the old wording
  would have lost. The operator gave none of their own.
- **Supersedes:** rr-join-j2-tooling-1 (in part: the sentence's text)

### rr-j2-rig-5 — the tests that start the daemon themselves

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Beyond the shared rig's call sites (rr-j2-rig-4), seven more
  tests start the daemon on a bare temp dir as its state directory, each
  leaving the early lock file behind. How far should the fix go?
- **Decision:** All seven: each makes its state directory inside a temp dir of
  its own and keeps it alive, with the cited pins among them re-proved by
  splices (two on the development machine, one on the Windows test machine
  under rr-join-j2-mjolnir-3).
- **Why:** The operator picked the recommended option. The arbiter's
  reasons: the leak is this branch's own, added with the early lock, and
  rr-j2-rig-4's direction was to fix every site rather than carve one out.
- **Supersedes:** none

### rr-j2-rig-4 — every test call site

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-j2-rig-2 moved the remaining test call sites' state
  directories one level down. Two of those sites hold pins that evidence
  records cite, so changing them needs fresh discrimination proofs, and one
  of the two is a live Linux sandbox test that only the Linux test machine
  can prove. Should that site be left as it is, with its leftover lock file
  filed as owed?
- **Decision:** No: the change goes in at that site too, and its pin's proof
  may be re-run on the Linux test machine. The arbiter's reading adds that
  the change goes through one rig entry point that takes the state directory
  together with the temp dir it is made in, with no older entry point kept
  and no owed item filed; that both cited pins get a splice re-run by a
  fresh verifier, the hermetic one on the development machine and the live
  one on the Linux test machine under its fleet lock; and that the go covers
  that one re-run there and nothing else.
- **Why:** The operator saw no reason to leave one site unfixed: a proof run
  on the Linux test machine, and being asked for it, are small costs.
- **Supersedes:** none

### rr-join-j2-identity-1 — when identity takes the early lock

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** rr-join-j2-plan-2 said `identity` takes the early lock only
  when it must create a key; the later, operator-approved Tooling sentence
  (rr-join-j2-tooling-1) says every subcommand that changes the state
  directory takes it first, and writing the identity file is such a change.
  Separately, the read path outside the lock could still create a capability
  key through the one capability loader `proxenos-mesh` exported, if the file
  vanished between a check and the load.
- **Decision:** Provisionally until the PR's review round: `identity` takes the
  early lock whenever it would write anything under the state directory (make
  a key, or write a missing or stale identity file) and none to read existing
  keys and print; when the lock is busy it still shows the identity and says
  the file was not saved, and that line joins the strings list for the
  operator. The read path uses the load-only `load_capability_key`, added as a
  second name on the same `proxenos-mesh` re-export (rr-j2-mayedit-1 grows from
  one name to exactly these two), and a pin shows it creates nothing when the
  key is absent at load time.
- **Why:** The approved Tooling sentence is the operator's and later than
  rr-join-j2-plan-2, so it governs; a race that can be removed by construction
  is not carried as a residual.
- **Supersedes:** rr-join-j2-plan-2 (in part: when `identity` takes the early
  lock); rr-j2-mayedit-1 (in part: the re-export grows to two names)

### rr-j2-rig-2 — the remaining test call sites

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** After rr-j2-rig-1, the test call sites that hand the shared rig
  a temp dir of their own as the state directory still leave a lock file in
  the system temp directory. Do they move too?
- **Decision:** Yes, provisionally until the PR's review round: in a later
  commit of the same PR, path-only; anything beyond the state-dir path goes
  back to the arbiter. rr-j2-rig-1 stands as written.
- **Why:** So that no daemon-starting test leaves a stray lock file behind.
- **Supersedes:** none

### rr-join-j2-startorder-1 — the start order past the early lock

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** With the early lock taken first (rr-join-j2-plan-1), should the
  store's state-directory preparation also move ahead of the config read, so
  that on Windows the directory is judged before `config.toml` in it is read?
  rr-join-j2-plan-1 did not rule on it.
- **Decision:** No, provisionally until the PR's review round: the early lock
  first, then everything as before. The config layer and its refusals run
  under the held lock, and the preparation stays inside `Store::open_prepared`
  at the store open. A concrete exposure in the existing Windows order, if one
  can be stated, becomes its own owed item; none is filed by default.
- **Why:** It is the one start-order change that was ruled; a start a config
  refusal stops still touches no state, so existing statements that those
  checks run before any state is touched stay true; the exclusion is the same
  either way; and on Windows `config.toml` is already judged on its read handle
  before use.
- **Supersedes:** none

### rr-join-j2-tooling-1 — the Tooling sentence on Store::open

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** partly superseded by rr-join-j2-tooling-2
- **Question:** With the early lock (rr-join-j2-plan-1), CLAUDE.md's Tooling
  sentence calling `Store::open` the only migrations/lock path is no longer
  exact. What replaces it?
- **Decision:** The arbiter's recommended wording, approved as written. It
  replaces "`Store::open` is the only migrations/lock path (tests:
  `tempfile::TempDir`); never bypass `SqliteAuditLog::open` (the genesis-hash
  check)." with: "`Store::open` (and `Store::open_prepared`, its startup form)
  is the only migrations path and the only taker of `daemon.lock`; startup and
  every `proxd` subcommand that changes the state dir take the early lock
  beside the state dir first (tests: `tempfile::TempDir`); never bypass
  `SqliteAuditLog::open` (the genesis-hash check)." Condition: the arbiter
  checks it against the join base part (the first build of the join design: the daemon's join, leave and identity commands)'s landing commit, and a mismatch (a
  rename, or a state-changing subcommand without the lock) returns it to the
  operator. That commit also lists the four other normative lines naming
  `Store::open` and whether each is still true; one that is not is a
  stop-and-ask.
- **Why:** The draft offered first was not literally true of the code: startup
  opens the store through `Store::open_prepared`, both entry points end in the
  same private tail that takes `daemon.lock` and runs the migrations, and a
  key-making `identity` takes the lock too.
- **Supersedes:** none

### rr-j2-rig-1 — the shared test rig's state directory

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Under the early lock, a daemon whose state directory is a bare
  temp dir leaves its lock file in the system temp directory. Should the PR of the join
  base part (the first build of the join design: the daemon's join, leave and identity commands) move the shared daemon test rig's state directory one level
  down?
- **Decision:** Yes, in that PR, path-only; anything beyond the state-dir path
  goes back to the arbiter.
- **Why:** Otherwise the rig leaves stray lock files in the temp directory on
  every test host.
- **Supersedes:** none

### rr-j2-c5-1 — the early lock file and the removers

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** How is the last condition of rr-join-j2-plan-2 met (what the
  tools that delete a state directory do with the lock file left beside it)?
- **Decision:** One follow-up PR after the join base part (the first build of the join design: the daemon's join, leave and identity commands) merges changes the
  selfhost smoke test's state-dir argument, the Homebrew cask's `zap trash:`
  entry and the cask README's zap line, tracked as an owed item assigned at
  that merge. The join base part's PR description names the three.
- **Why:** If it is forgotten, empty dotfiles are left behind and nothing is
  blocked.
- **Supersedes:** none

### rr-j2-mayedit-1 — two proxenos-mesh edits

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** partly superseded by rr-join-j2-identity-1
- **Question:** May the join base part (the first build of the join design: the daemon's join, leave and identity commands) edit two places in `proxenos-mesh`
  outside its allowed files: a re-export, and two texts saying the capability
  key is never generated?
- **Decision:** Yes, provisionally until the PR's review round: exactly one
  name (`load_or_create_capability_key`) added to the crate's existing
  `pub use keyfile::{…}`, and, in the supervisor, text only: the startup log
  line for a seat with no capability key and the `capability_key_path` field
  doc. The log line's new wording joins the strings list for the operator; the
  field doc stays true of startup (which only loads the key) and says who makes
  it; the commit message quotes both texts before and after.
- **Why:** Stale texts would tell an operator that a key is never generated.
- **Supersedes:** none

### rr-join-j2-idfile-1 — the identity file

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does the join base part (the first build of the join design: the daemon's join, leave and identity commands) write the machine's identity file
  for the phone, and under what extension? The extension came from a scratch
  build and was unruled.
- **Decision:** At `<state_dir>/mesh/identity.proxid` now. The `.proxid`
  extension and its type name are provisional and marked so wherever they
  appear; before the first tester build the coined name gets a prior-art check
  and the phone side's confirmation, and returns to the operator once. The join
  design work (the authors of the join PRD) writes the definition into the join PRD.
- **Why:** The operator picked the recommended option, whose case was that a
  coined name gets a prior-art check before testers see it.
- **Supersedes:** none

### rr-join-j2-block-1 — the pasted join block

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** What text format does a person paste into the join command?
- **Decision:** As proposed: a first line `proxenos-join v1`, then
  `root-pub <base64>` and `snapshot <base64>`, and optionally
  `coordinator <64 hex> <relay url>`, an unsigned hint printed only when the
  verified snapshot confirms it. Files remain the other way in. The join base
  part (the first build of the join design: the daemon's join, leave and identity commands) builds the reader; the join design work (the authors of the join PRD) writes the format into the join
  PRD so the phone's writer matches.
- **Why:** None recorded beyond the format's own description.
- **Supersedes:** none

### rr-join-j2-code-1 — the join code

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** How is the join code (the short code a machine shows once its
  join has verified and installed) computed and shown?
- **Decision:** As proposed: SHA-256 over the label `proxenos/join-code/v1`, the
  installed snapshot file's exact bytes and the endpoint id; the first 40 bits
  as 8 Crockford base32 characters in two groups of four; committed vectors.
  The length is a usability choice, unmeasured. The join design work (the authors of the join PRD) writes the
  definition into the join PRD; the join design text already approved is not
  changed.
- **Why:** The operator picked the recommended option, whose case was that a
  versioned label leaves room for a v2 and that the form matches the join PRD's
  ruled join-code item.
- **Supersedes:** none

### rr-join-j2-plan-2 — the rest of the join base plan

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** partly superseded by rr-join-j2-identity-1
- **Question:** The plan of the join base part (the first build of the join design: the daemon's join, leave and identity commands) beyond the early lock and the three
  phone contracts (the join code, the pasted block, the identity file): the install record's form and custody; what the join command
  prints about a coordinator and its relay; whether `identity` takes the early
  lock; whether the build may add an accessor to `proxenos-mesh-cert`; whether
  the commands' strings go to the operator.
- **Decision:** Provisional until the PR's review round, and offered to the
  operator, who vetoed none. The install record proceeds as the plan wrote it,
  with conditions: join and leave prepare the state directory before reading
  the record or `config.toml` (on Unix the record's custody is the 0700
  directory, not a check by the reader); the no-replace install is pinned at
  the hard link itself, on Unix and Windows; a file system without hard links
  refuses the join by name, never falling back to rename or copy; leave refuses
  a snapshot of an unsupported version under the recorded root and prints the
  manual removal; the plan states what the tools that delete a state directory
  do with the lock file beside it (settled by rr-j2-c5-1). The printed config
  lines apply the later config write's checks: a coordinator is named only when
  it is a verified member, not this machine, and its relay is in the signed
  set; mixed or incomplete coordinates refuse; no entitlement table is printed
  for a non-production relay, and `main` carries no beta-infrastructure
  constant. `identity` takes the early lock only when it must create a key. No
  `proxenos-mesh-cert` change: the capability-key binding is checked through
  the public API (an envelope minted with this machine's key, verified against
  the verified set). The prompt and refusal strings go to the operator as a
  list before the PR merges.
- **Why:** An accessor would add public surface to the signing crate for one
  caller, and the public-API route is the check a peer makes; the install
  record's conditions follow from a code fact check (the Unix reader judges
  nothing; the no-replace link was unexercised on Windows and is absent on FAT
  and exFAT; the pre-check pins do not reach the link; the snapshot verifier
  errors on an unsupported version; the lock file outlives a deleted state
  directory).
- **Supersedes:** none

### rr-join-j2-plan-1 — the early lock

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** How do daemon startup and the join commands avoid working on the
  same state directory at once, before anything opens the store?
- **Decision:** One lock file beside the state directory,
  `<canonical parent>/.<name>.proxd-lock`, taken before anything else with the
  same mechanism as the store's `StateLock`; `Store::open` keeps its own
  `daemon.lock`. The lock's own file is created as it is acquired, which the
  arbiter read as within the pick. Every daemon start takes it; a start refuses
  where the parent directory is not writable; the file is never deleted; older
  daemons are still excluded through `daemon.lock`, except one started in the
  middle of a join, which the user guide covers. This ruling does not decide
  where the store's state-directory preparation runs relative to the config
  read. A code fact check of the layouts in the repository found none whose
  state-directory parent the daemon's account cannot write; the Windows seat's
  task is defined outside the repository and was not checked.
- **Why:** None recorded beyond the trade-offs shown: the alternative's Windows
  custody costs.
- **Supersedes:** none
