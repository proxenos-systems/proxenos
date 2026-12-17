| Id | Date | Decision |
|---|---|---|
| rr-hold-3 | 2026-11-15 | Superseded by rr-hold-4. Operator: the hold on outside onboarding (owed t13/83) stays in force; whether it ends with or without the relay's submission door (where a mesh member submits a new member list to the relay) is asked again once that door's first run reports. [§](#rr-hold-3--the-onboarding-holds-end-is-asked-again-after-the-relay-doors-first-run) |
| rr-join-p1-h-1 | 2026-11-15 | Operator: running the join again on a machine that already has its settings file `join.toml` is refused if the member list differs; the person leaves first, then joins. [§](#rr-join-p1-h-1--a-re-join-with-a-different-member-list-is-refused) |
| rr-join-p1-f-1 | 2026-11-15 | Operator: the join refuses a member-list file older than the installed one and changes nothing. [§](#rr-join-p1-f-1--an-older-member-list-file-is-refused) |
| rr-join-p1-d-1 | 2026-11-15 | Operator: the join's own settings file is `<state_dir>/join.toml`, next to `config.toml` and judged under the same custody rule. [§](#rr-join-p1-d-1--the-joins-settings-file-sits-next-to-configtoml) |
| rr-join-p1-c-1 | 2026-11-15 | Operator: in the first build, a machine set up by the join with no typed mesh table gets a corrected message and no relay picker; a picker without that table is owed (t13/97). [§](#rr-join-p1-c-1--no-relay-picker-without-a-typed-mesh-table-in-the-first-build) |
| rr-join-p1-b-1 | 2026-11-15 | Operator: the join's settings file records its root; if the root differs, the daemon refuses to start before contacting anyone. [§](#rr-join-p1-b-1--the-joins-settings-file-records-its-root) |
| rr-join-p1-a-1 | 2026-11-15 | Operator: stale coordinator entries typed in the config cannot hide the join's coordinator. [§](#rr-join-p1-a-1--typed-entries-cannot-hide-the-joins-coordinator) |
| rr-join-p1-approve-1 | 2026-11-15 | Operator: approved by name the normative wording of the first join plan (the `join.toml` settings file), at the head `e1196670` (its PRD's sha256 `95f6b7b23788…`) of the design for joining a machine to a mesh from the phone; the text lands later, with its build. [§](#rr-join-p1-approve-1--the-first-join-plans-normative-wording-is-approved-by-name) |
| rr-join-base-approve-1 | 2026-11-15 | Operator: approved by name the base rule for join and leave, an invariants paragraph and a CLAUDE.md headline, at the head `e1196670` (its PRD's sha256 `95f6b7b23788…`) of the design for joining a machine to a mesh from the phone; the text lands later, with its build. [§](#rr-join-base-approve-1--the-base-rule-for-join-and-leave-is-approved-by-name) |
| rr-join-g-paths-1 | 2026-11-15 | Operator: join and leave refuse a custom trust path and act only inside `<state_dir>/mesh/`. [§](#rr-join-g-paths-1--join-and-leave-use-only-the-default-trust-paths) |
| rr-join-g-owns-1 | 2026-11-15 | Operator: leave still removes the member list after later updates, as long as the root the join recorded signed it. [§](#rr-join-g-owns-1--leave-removes-a-later-member-list-from-the-same-root) |
| rr-join-e-1 | 2026-11-15 | Operator: the first join build asks the person to stop the daemon before join or leave; doing without that manual stop is owed usability work (t13/96). [§](#rr-join-e-1--for-now-the-person-stops-the-daemon-before-join-or-leave) |
| rr-signed-names-holder-1 | 2026-11-14 | Operator: for a later plan on signed machine names, no box that Proxenos runs may read those names; the plan sizes two ways to keep that, and the operator chooses on the numbers. [§](#rr-signed-names-holder-1--no-proxenos-box-reads-machine-names) |
| rr-signed-names-rename-1 | 2026-11-14 | Operator: for that later plan, a machine's signed name can be changed, by a signing act on the phone, and always matches the phone's name; a stance, not an approved format. [§](#rr-signed-names-rename-1--signed-machine-names-can-be-renamed) |
| rr-signed-names-when-1 | 2026-11-14 | Operator: machine names signed for a mesh wait for a plan written after the release work; nothing is built before public release. [§](#rr-signed-names-when-1--signed-machine-names-wait-for-the-release-work) |
| rr-join-rebuild-1 | 2026-11-14 | Operator: moving a machine to a different root stays two steps, leave and then join; the one-step form is owed usability work (t13/93) that blocks nothing for public release. [§](#rr-join-rebuild-1--moving-to-a-new-root-is-leave-then-join) |
| rr-join-j2-go-1 | 2026-11-14 | Spent. Operator: the base part of the first join build launched on the Sunday, alongside that week's other sessions; it writes no settings and submits nothing to the relay. |
| rr-join-p1-relaunch-1 | 2026-11-14 | Spent. Operator: the join plan session was relaunched that night, to return the settings write as a file of the join's own and bring its second plan in line with the rulings on the relay's submission door. |
| rr-join-q2-rate-1 | 2026-11-14 | Operator: the relay's submission door (where a mesh member submits a new member list to the relay) has no per-mesh charge, only the box-wide connection cap and read deadline; the cost of a flood of refused submissions is measured first. [§](#rr-join-q2-rate-1--no-per-mesh-charge-at-the-submission-door) |
| rr-join-q2-mem-1 | 2026-11-14 | Operator: how much the relay's submission door (where a mesh member submits a new member list to the relay) remembers about refused strangers is measured before it is chosen, and the door serves nowhere until then. [§](#rr-join-q2-mem-1--the-submission-doors-memory-of-strangers-is-measured-first) |
| rr-join-q2-secreview-1 | 2026-11-14 | Operator: the listener of the relay's submission door (where a mesh member submits a new member list to the relay) gets its own security review at code-complete, before it is enabled on any relay. [§](#rr-join-q2-secreview-1--a-security-review-before-the-submission-door-runs-anywhere) |
| rr-join-q2-gate-1 | 2026-11-14 | Operator: the install-gate change closes the window on both paths, the relay's submission door (where a mesh member submits a new member list to the relay) and the existing publish path. [§](#rr-join-q2-gate-1--the-install-gate-change-covers-both-paths) |
| rr-join-q2-when-1 | 2026-11-14 | Operator: only the join step submits to the relay's submission door (where a mesh member submits a new member list to the relay), and only once; the daemon never does. [§](#rr-join-q2-when-1--only-the-join-step-submits-once) |
| rr-join-q2-form-1 | 2026-11-14 | Operator: both candidate forms of the relay's submission door (where a mesh member submits a new member list to the relay) are tried in the relay builder's first run, and the choice returns with the results. [§](#rr-join-q2-form-1--both-forms-of-the-submission-door-are-tried-first) |
| rr-join-q2-who-1 | 2026-11-14 | Operator: the relay's submission door (where a mesh member submits a new member list to the relay) accepts submissions only from a machine named in that mesh's member list. [§](#rr-join-q2-who-1--only-listed-members-may-submit) |
| rr-join-q1-dir-1 | 2026-11-14 | Partly superseded by rr-join-p1-d-1. Operator: the join's settings come back as a file the join owns, not as a second writer of `config.toml`, whose only writer stays the app. [§](#rr-join-q1-dir-1--the-joins-settings-become-a-file-the-join-owns) |
| rr-join-q1c-1 | 2026-11-14 | Superseded by rr-join-q1-dir-1. Operator: leaving a mesh would print the config lines to delete by hand, with a receipt as a later plan. |
| rr-join-q1b-2 | 2026-11-14 | Operator: accepted a narrowing of rr-join-entitlement-1: on a built-in ring, an entitlement address passed as an argument must be that ring's own. [§](#rr-join-q1b-2--an-entitlement-address-on-a-built-in-ring-must-be-that-rings) |
| rr-join-q1b-1 | 2026-11-14 | Operator: on mixed relay rings or missing coordinates, the join's settings write writes nothing and leaves relay selection alone. [§](#rr-join-q1b-1--mixed-rings-or-missing-coordinates-stop-the-settings-write) |
| rr-join-q4-1b | 2026-11-14 | Operator: the by-hand member-list copy on a basic-tier relay, whose boxes keep no member list, is settled when that tier is built. [§](#rr-join-q4-1b--the-basic-tiers-by-hand-copy-waits-for-that-tier) |
| rr-join-p1-model-1 | 2026-11-13 | Spent. Operator: set the join plan session to run on Fable 5.2 at high effort, launched that night. |
| rr-windows-join-1 | 2026-11-13 | Operator: a Windows install and service path is owed (t13/90), due before any Windows tester joins, and is not a condition of the hold on outside onboarding. [§](#rr-windows-join-1--a-windows-install-path-is-owed-not-a-hold-condition) |
| rr-join-delivery-1 | 2026-11-13 | Operator: the later plan for delivering grant changes looks first at members passing grant bindings to each other. [§](#rr-join-delivery-1--grant-bindings-travel-member-to-member-first) |
| rr-join-grants-1 | 2026-11-13 | Operator: grants at add wait for the phone-driven add to ship, and then come from the phone's single compose engine. [§](#rr-join-grants-1--grants-at-add-wait-with-one-composer) |
| rr-join-j1-model-1 | 2026-11-13 | Spent. Operator: set the join's host-side spike to run on Opus 5.5 at high effort with a Fable advisor. |
| rr-join-entitlement-1 | 2026-11-13 | Partly superseded by rr-join-q1b-2. Operator: the join step has Proxenos's own entitlement addresses built in for each ring; any other address must be shown and confirmed. [§](#rr-join-entitlement-1--the-join-knows-proxenoss-own-entitlement-addresses) |
| rr-join-envelope-1 | 2026-11-13 | Operator: join files get lighter protections in the first build; whether they also get a sealed envelope is decided after the first attended add. [§](#rr-join-envelope-1--lighter-protections-for-join-files-now) |
| rr-join-installed-1 | 2026-11-13 | Operator: a newly joined machine shows a short code that is typed on the phone to confirm the install; without it the add stays pending. [§](#rr-join-installed-1--a-joined-machine-confirms-its-install-with-a-short-code) |
| rr-join-importer-1 | 2026-11-13 | Operator: tester builds of the root app refuse imported requests that add a machine or change a member's keys; development builds keep the full importer. [§](#rr-join-importer-1--tester-builds-restrict-the-request-importer) |
| rr-join-greenlight-1 | 2026-11-13 | Spent. Operator: greenlit only the first step of the join plan, a host-side spike, to start that night under the same terms as the phone-side compose spike; nothing else was built until the plans came back. |
| rr-join-q6-1 | 2026-11-13 | Operator: on a mesh with no relay, the first build's join step prints a peer entry for each existing machine to paste; finding peers from membership gets its own plan. [§](#rr-join-q6-1--the-first-build-prints-peer-entries-to-paste) |
| rr-join-q5-1 | 2026-11-13 | Partly superseded by rr-join-q1-dir-1. Operator. 2026-11-13: the join's settings write is planned now, so the first build can carry it. 2026-11-14, a separate ruling recorded under the same id: at the fingerprint prompt the machine shows none of its own until what is typed from the phone matches. [§](#rr-join-q5-1--the-settings-write-is-planned-now-2026-11-13-the-fingerprint-prompt-shows-nothing-until-typed-2026-11-14) |
| rr-join-q4-1 | 2026-11-13 | Operator: the first build keeps the by-hand member-list copy at each add, while a relay rule to remove it is planned; an upload from the phone is not. The next day's Q4 ruling is rr-join-q4-1b. [§](#rr-join-q4-1--the-by-hand-copy-stays-in-the-first-build-a-relay-rule-is-planned) |
| rr-join-q3-1 | 2026-11-13 | Partly superseded by rr-hold-3; rr-hold-4. Operator. 2026-11-13: no camera in the first build; the word comparison is always required. 2026-11-14, a separate ruling recorded under the same id: the hold on outside onboarding (owed t13/83) stands as ruled. [§](#rr-join-q3-1--the-first-build-has-no-camera-2026-11-13-the-onboarding-hold-stands-2026-11-14) |
| rr-join-q2-1 | 2026-11-13 | Partly superseded by rr-join-q5-1. Operator: at every add each device must read the other: words chosen on the phone, and a fingerprint entered on the machine. [§](#rr-join-q2-1--each-device-reads-the-other-at-every-add) |
| rr-join-launch-1 | 2026-11-13 | Spent. Operator: the join design session launched that night, once the arbiter had cleared its kickoff. |
| rr-join-model-1 | 2026-11-13 | Spent. Operator: set the session designing how a machine joins a mesh from the phone to run on Fable 5.2 at high effort. |
| rr-join-idea-7 | 2026-11-12 | Operator: the join track is named `join-ceremony`, its PRD to live under `docs/prds/join-ceremony/`. |
| rr-join-idea-6 | 2026-11-12 | Spent. Operator: one design session works all the ideas for how a machine joins a mesh, rather than several sessions each taking a part. |
| rr-join-idea-5 | 2026-11-12 | Operator: the join plan must answer whether one app can both join machines and manage the root, with its networked part kept outside the signing process; one app is the preferred end state. [§](#rr-join-idea-5--the-join-plan-answers-the-one-app-question) |
| rr-join-idea-3 | 2026-11-12 | Operator: the join plan weighs both ways of getting join files to the phone (a networked companion app, and a direct device-to-device transfer), and says for each how many apps a person needs. [§](#rr-join-idea-3--the-join-plan-weighs-both-carriers-and-counts-the-apps) |
| rr-join-idea-2 | 2026-11-12 | Spent. Operator: distributing the join files gets a dedicated design track of its own, plan first, after W3. |
| rr-compose-scope-2 | 2026-11-13 | Operator: composing renewals and relay edits on the phone becomes the next slice of phone-side compose, after adding the relay ships; it is unsized until planned. [§](#rr-compose-scope-2--composing-renewals-and-relay-edits-on-the-phone-is-the-next-slice) |
| rr-compose-q8-3 | 2026-11-13 | Partly superseded by rr-hold-3; rr-hold-4. Operator: refining rr-compose-q8-1, the hold on outside onboarding (owed t13/83) ends once slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and a phone-driven add on a managed relay that needs no by-hand step have both shipped. [§](#rr-compose-q8-3--the-onboarding-hold-ends-with-slice-a-and-a-by-hand-free-add-on-a-managed-relay) |
| rr-compose-s1-start-1 | 2026-11-13 | Spent. Operator: set the phone-side compose host spike to start that night on Fable 5.2 at high effort. |
| rr-compose-q3-1 | 2026-11-13 | Operator: edits to the root app's guarded files or its bounded-egress guard script are not approved as a class; each comes to the operator by name, as a plan showing its lines and reason. [§](#rr-compose-q3-1--guarded-file-edits-come-to-the-operator-one-by-one) |
| rr-compose-q11-1 | 2026-11-13 | Operator: slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) may sign against a named member list the phone has never installed; the join design (how a new machine joins a mesh from the phone) must close that gap for adding a machine. [§](#rr-compose-q11-1--slice-a-accepts-the-named-list-limit-the-join-design-closes-it) |
| rr-compose-q8-2 | 2026-11-13 | Operator: no interim desktop compose option is built; if an outside tester is helped by hand first, the key step happens on their own machine in that session. [§](#rr-compose-q8-2--no-interim-desktop-compose-option) |
| rr-compose-q1-1 | 2026-11-13 | Operator: the phone-side compose plan lives under `docs/prds/phone-compose/`, apart from the release-readiness PRD. |
| rr-compose-q8-1 | 2026-11-13 | Partly superseded by rr-compose-q8-3. Operator: outside-tester onboarding (owed t13/83's hold) waits for slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and for the phone-driven add as well; the operator and the testers they set up by hand are exempt. [§](#rr-compose-q8-1--outside-onboarding-waits-for-the-phone-driven-add-too) |
| rr-compose-q7-1 | 2026-11-13 | Operator: the compose request format is defined once, in Rust, with committed test vectors; the first iOS build emits it with a small Swift encoder checked against them. [§](#rr-compose-q7-1--one-rust-definition-of-the-request-format-with-a-swift-encoder) |
| rr-compose-q6-1 | 2026-11-13 | Operator: the root app ships the Proxenos relay's details as a built-in constant for each ring, with a manual fallback, and one named guard-script edit pins exactly those addresses. [§](#rr-compose-q6-1--a-built-in-relay-constant-per-ring-with-a-manual-fallback) |
| rr-compose-q5-1 | 2026-11-13 | Operator: join files travel through the system share sheet, with both device comparisons required and the root app registering its file type; the signing process gains no network sender. [§](#rr-compose-q5-1--join-files-travel-through-the-share-sheet-with-required-checks) |
| rr-compose-scope-1 | 2026-11-13 | Operator: adding a machine and moving files between devices leave phone-side compose for the join design (how a new machine joins a mesh from the phone); phone-side compose keeps slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and its engine. [§](#rr-compose-scope-1--adding-a-machine-and-moving-files-move-to-the-join-design) |
| rr-compose-q9-1 | 2026-11-13 | Operator: adding the relay ships first, without grants; grants move into the design for adding a machine, with naming the machine on the same screen as an input to that design. [§](#rr-compose-q9-1--grants-move-into-the-add-a-machine-design) |
| rr-compose-q4-1 | 2026-11-13 | Operator: a mesh composed on the phone aims for a coordinator that holds no capability key, planned first with a survey of what uses such keys; a key the phone creates and then discards is the fallback. [§](#rr-compose-q4-1--a-phone-composed-mesh-aims-for-a-coordinator-with-no-capability-key) |
| rr-compose-q10-1 | 2026-11-13 | Operator: a new machine generates its own capability key and presents only its public identity; this is designed in the join design (how a new machine joins a mesh from the phone). [§](#rr-compose-q10-1--a-new-machine-creates-its-own-capability-key) |
| rr-compose-path-4 | 2026-11-12 | Spent. Operator: owed t13/85's Blocking line, as recommended: Gate BETA for outside distribution: no outside tester's mesh is composed, hand-held first testers included, unless the coordinator's capability key is made and destroyed on the tester's own machine and never reaches a company machine; internal testing is not gated. |
| rr-compose-path-3 | 2026-11-12 | Operator: until the compose design's questions are ruled, no outside tester's mesh is composed, hand-held first testers included, unless its coordinator's capability key is created and destroyed on the tester's own machine and never reaches a company machine (owed t13/85). [§](#rr-compose-path-3--no-outside-testers-mesh-while-a-company-machine-could-hold-its-coordinators-key) |
| rr-compose-path-2 | 2026-11-11 | Operator: the phone-side compose design runs in parallel with W2 and W3 rather than after W3, and produces a PRD. [§](#rr-compose-path-2--phone-side-compose-runs-in-parallel-as-a-prd) |
| rr-coord-p1-fix4-2 | 2026-11-15 | Spent. Arbiter: the fourth fix brief and reader note for coordinator-roles part 1 (the rule for mesh members with no capability key) were not cleared as written; four amendments followed, one adding every place in the plan that lists choice J's answers. |
| rr-coord-p1-split-2 | 2026-11-15 | Operator: the fail-closed choices H, I and J remain inside coordinator-roles part 1 (the rule for mesh members with no capability key) rather than becoming a separate item. [§](#rr-coord-p1-split-2--the-fail-closed-choices-remain-part-of-coordinator-roles-part-1) |
| rr-coord-p1-fix4-1 | 2026-11-15 | Spent. Operator: a single fix round addressed all seven open items of coordinator-roles part 1 (the rule for mesh members with no capability key), followed by one independent delta read, which came back clear. |
| rr-coord-p1-split-1 | 2026-11-15 | Spent. Arbiter: while a further independent read of coordinator-roles part 1 (the rule for mesh members with no capability key) was running, nothing went to it that would change what its clear means; separability went only as an added question, and the PRD stayed unedited until the report. |
| rr-coord-p1-fix3-3 | 2026-11-15 | Spent. Arbiter: three lines of the coordinator-roles part 1 plan (the rule for mesh members with no capability key) that conflicted with one corrected fact were fixed in the same commit, as corrections only; whether the transport signatures are normative stays the operator's call. |
| rr-coord-p1-fix3-2 | 2026-11-15 | Arbiter: after rr-coord-p1-failclosed-1, the fix form is not re-posed by picker; the independent reviewer evaluates the fail-closed options and writes each as a proposed choice with its warrant. [§](#rr-coord-p1-fix3-2--the-reviewer-writes-the-fail-closed-options-as-proposed-choices) |
| rr-coord-p1-failclosed-1 | 2026-11-15 | Operator: the two places coordinator-roles part 1 (the rule for mesh members with no capability key) leaves open should fail closed; no shape is chosen until options arrive with a warrant. [§](#rr-coord-p1-failclosed-1--fail-closed-is-the-direction-for-the-two-open-places) |
| rr-coord-p1-fix3-1 | 2026-11-15 | Spent. Arbiter: the reader committed the second fix of coordinator-roles part 1 (the rule for mesh members with no capability key) before the third round, and the independent reviewer, not the reader, wrote the fix for the incoming-serving finding in that round. |
| rr-coord-p1-f-2 | 2026-11-15 | Operator: refining rr-coord-p1-f-1, a keyless machine refuses through a hook on every new outgoing dial and by closing the connections it dialled itself when it loses its own key. [§](#rr-coord-p1-f-2--the-keyless-refusal-is-a-dial-hook-plus-closing-its-own-connections) |
| rr-coord-p1-d-1 | 2026-11-15 | Operator: when a peer turns keyless, the seat logs its own close reason, a refused handshake sends its own reason text, and a refused dial keeps today's unreachable answer. [§](#rr-coord-p1-d-1--what-a-keyless-refusal-says-on-the-wire-and-in-the-log) |
| rr-coord-p1-e-1 | 2026-11-15 | Operator: a refusal caused by a member's missing capability key gets its own audited denial reason, not the not-a-member one. [§](#rr-coord-p1-e-1--a-new-denial-reason-for-a-missing-capability-key) |
| rr-coord-p1-g-1 | 2026-11-15 | Operator: the keyless check applies per operation: refuse when the enforcing seat, or the peer the operation names, is keyless; keyed peers sharing the grant are unaffected. [§](#rr-coord-p1-g-1--the-keyless-check-is-per-operation) |
| rr-coord-p1-f-1 | 2026-11-15 | Operator: while it has no capability key, a machine refuses every dial of its own that is not for coordination, on demand as well as in the background. [§](#rr-coord-p1-f-1--a-keyless-machine-refuses-its-own-non-coordination-dials) |
| rr-coord-p1-b-1 | 2026-11-15 | Operator: a seat accepts nothing started by a keyless member, with no exception. [§](#rr-coord-p1-b-1--a-seat-accepts-nothing-a-keyless-member-starts) |
| rr-coord-p1-a-1 | 2026-11-15 | Operator: the keyless-member rule applies at every endpoint unless that endpoint opts out, and every membership check must state its keyless answer. [§](#rr-coord-p1-a-1--the-keyless-member-rule-is-on-by-default-at-every-endpoint) |
| rr-coord-p1-pose-1 | 2026-11-15 | Spent. Arbiter: re-posed the choices of coordinator-roles part 1 (the rule for mesh members with no capability key) after the operator objected to weighing a change's churn against getting it right, and moved its choice A recommendation to the form that fails closed. |
| rr-coord-roles-launch-1 | 2026-11-14 | Spent. Operator: the session for the coordinator-roles design (where a mesh's coordinator runs, and what a member with no capability key may do) set to run on Fable 5.2 at high effort and to launch that night. |
| rr-coord-roles-backup-1 | 2026-11-14 | Spent. Operator: the coordinator-roles design's working branch may be pushed to the private remote after each commit, as a backup only. [§](#rr-coord-roles-backup-1--the-coordinator-roles-design-branch-is-backed-up-only) |
| rr-coord-default-1 | 2026-11-14 | Operator: a plan in which the daemon runs a coordinator unless a host turns it off comes back with its warrant, exact text and size, outside the first phone slice. [§](#rr-coord-default-1--a-plan-for-a-coordinator-running-by-default) |
| rr-keyless-census-2 | 2026-11-15 | Operator: the iPad test mesh is checked for members without a capability key as well as the house mesh (the maintainer's own machines). [§](#rr-keyless-census-2--the-ipad-test-mesh-is-checked-too) |
| rr-keyless-census-1 | 2026-11-15 | Operator: mesh members are checked for a missing capability key and given one if they lack it. [§](#rr-keyless-census-1--a-census-of-members-without-a-capability-key) |
| rr-keyless-a-1 | 2026-11-14 | Operator: the phone omits the capability-key field for a member that has none, rather than writing an empty value. [§](#rr-keyless-a-1--a-member-without-a-key-is-written-with-the-field-omitted) |
| rr-w3-close-1 | 2026-11-14 | Spent. Arbiter: answered W3's three close items; among them, the runbook's one live drafting call on a local model, which no planned run had completed, was run once and recorded rather than met by an earlier unplanned call. |
| rr-w3-step3-1 | 2026-11-14 | Spent. Arbiter: W3's cutoff deletion lines were edited twice before they ran; the deletions themselves were the operator's to run. |
| rr-w3-step2-2 | 2026-11-14 | Spent. Arbiter: W3's cutoff read of the production entitlement log stands on its timestamps; its three counters were an instrument error, an erase-line control sequence at the start of each log line that a colour-only filter left in, and are not used; production is not read again. |
| rr-w3-step2-1 | 2026-11-14 | Spent. Arbiter: one read-only remote command in W3's cutoff step was corrected before it ran. |
| rr-w3-recount-1 | 2026-11-14 | Spent. Arbiter: cleared the instrument check for the Windows seat's next-day audit re-count; under the same id, the re-count read zero, and all three seats' next-day reads passed. |
| rr-w3-sleep-1 | 2026-11-14 | Spent. Operator: mac-dev's next-day voucher read counts as a pass, with its deviation recorded: the Mac slept once, for two seconds on battery, inside the window. |
| rr-w3-localdraft-2 | 2026-11-13 | Spent. Operator: sessions outside the coordinator's own were also told to make no local-model drafting call through the live daemon until the arbiter said W3's cutoff step was recorded. |
| rr-w3-localdraft-1 | 2026-11-13 | Spent. Arbiter: one local-model drafting call made through mac-dev's live daemon during W3's window leaves the next-day reads valid; W3 records and attributes it, and until the cutoff is recorded no session on mac-dev drafts through the live daemon or the house mesh. |
| rr-w3-pubprobe-1 | 2026-11-13 | Spent. Arbiter: W3's fetch probe under the publisher identity (`pub`), run with the voucher flag the hosted relay requires, counts as passed. |
| rr-w3-signing-check-1 | 2026-11-13 | Spent. Operator: mac-dev's sandbox signing check under enforcement ran that night on the running daemon, without a restart. |
| rr-w3-mjolnir-2 | 2026-11-13 | Spent. Arbiter: a cleared Windows console script failed on a variable-name clash caused by PowerShell's case-insensitive names: both process kills failed, leaving the scheduled task stopped and the old processes running, and its own success message was false; nothing switched, and a corrected revision was cleared and ran clean. |
| rr-w3-mjolnir-1 | 2026-11-13 | Spent. Arbiter: the Windows seat's console script needed one change before it was cleared. |
| rr-w3-bind-1 | 2026-11-13 | Spent. Arbiter: mac-dev's first bind on the new root showed the expected pattern; one late missing-voucher debug line about a second after the rebind is not counted as a failure, and the failure rule was restated for the next seats. |
| rr-w3-kit-1 | 2026-11-13 | Spent. Operator: W3's kit scripts, missing from two seats' checkouts at the pinned head, were copied to them with hashes matching the pin; W3 reported them removed at its close. |
| rr-w3-yubikey-1 | 2026-11-13 | Spent. Operator: two leftover finite-use signing allowances from an earlier live test were not carried to the new root. |
| rr-w3-forward-1 | 2026-11-13 | Spent. Operator: a failure during W3 is fixed forward on the new root, with no rollback to the old one; the runbook's rollback and same-root re-mint sections were not used. |
| rr-w3-plan-2 | 2026-11-13 | Spent. Arbiter: W3 could stage three local, reversible preparation steps on mac-dev before its plan was greenlit. |
| rr-w3-home-1 | 2026-11-13 | Operator: the house mesh (the maintainer's own machines) stays on the production profile, on the hosted relay fsn1 for now. [§](#rr-w3-home-1--the-house-mesh-keeps-the-production-profile) |
| rr-w3-plan-1 | 2026-11-13 | Spent. Operator: greenlit W3's session plan for re-rooting the house mesh. |
| rr-w3-step0-1 | 2026-11-13 | Spent. Arbiter: the Windows seat's read-only first step was put to the operator before W3's first seat move, as a request rather than a gate; the operator chose to run it then, and it closed when its two checks were met. |
| rr-w3-model-1 | 2026-11-12 | Spent. Operator: set W3 to run on Opus 5.5 at high effort with a Fable advisor. |
| rr-sleep-refresh-1 | 2026-11-12 | Spent. Operator: approved owed t13/88's Blocking line as recommended; the line lives in t13/88. |
| rr-w3-gate-1 | 2026-11-12 | Spent. Operator: W3 pinned a beta-branch head with every CI lane green that held both a sync PR from main and W2's docs PR, which carried the runbook; no order between the two was set. |
| rr-subnet-1 | 2026-11-12 | Spent. Operator: a planned home-network change was held until W3's cutoff result was recorded. |
| rr-w2-plan-25 | 2026-11-12 | Operator: the stopped production entitlement container's log is copied to the operator's archive beside the database archive, kept until the release and then deleted; `future/0325` and the PRD's archive row say so. [§](#rr-w2-plan-25--the-production-entitlement-log-is-archived-until-the-release) |
| rr-beta2-sync-6-4 | 2026-11-15 | Spent. Arbiter: PR #852, main merged into the beta branch, was clear to merge at its declared final head and no other. |
| rr-w2b-plan-4 | 2026-11-15 | Operator: the refund test on the iPad (reinstalling the development build over the TestFlight build on the live test root, the root key of the iPad test mesh, while the beta entitlement host is stopped) may run that night only if the TestFlight build showed the same root and its purchase bind (the subscription's binding signed with the root) was accepted. [§](#rr-w2b-plan-4--the-refund-test-runs-that-night-only-on-a-clean-result) |
| rr-w2b-plan-3 | 2026-11-15 | Operator: for the voucher test (proving which entitlement row mints the seats' relay vouchers), the test root's complimentary entitlement row may be removed and re-added straight after, under conditions. [§](#rr-w2b-plan-3--the-voucher-test-may-remove-and-re-add-the-test-roots-row) |
| rr-w2b-plan-2 | 2026-11-15 | Spent. Operator: the beta purchase test was to use the TestFlight build and a TestFlight account, as testers will, once the TestFlight install had gone ahead. |
| rr-w2b-plan-1 | 2026-11-15 | Spent. Operator: the TestFlight build was installed over the development-signed beta app on the iPad, which held the live test root (the root key of the iPad test mesh), under its terms: read the root's fingerprint and epoch, take a fresh encrypted backup, install, read again, and create nothing if the new build shows no root. |
| rr-lane-e-plan-1 | 2026-11-15 | Spent. Arbiter: greenlit the plan of the release-readiness docs PR that carries this fragment, provisional pending its review round; a ruling id reused for a second ruling gets one row carrying both rulings, each with its date. |
| rr-beta2-sync-6-3 | 2026-11-15 | Arbiter: a merge commit is checked by hand, not by the clerk's single-parent verify script; a changed script comes back to the arbiter to be read. [§](#rr-beta2-sync-6-3--merge-commits-are-checked-by-hand) |
| rr-beta2-sync-6-2 | 2026-11-15 | Spent. Arbiter: approved the main-into-beta sync's two commit messages as corrected. |
| rr-beta2-sync-6-1 | 2026-11-15 | Spent. Arbiter: did not approve the main-into-beta sync's two commit messages as first written. |
| rr-wave-rules-2 | 2026-11-15 | Operator: confirmed as written the caveats of rr-wave-rules-1. [§](#rr-wave-rules-2--the-operator-confirms-the-weeks-caveats) |
| rr-lane-e-model-1 | 2026-11-15 | Spent. Operator: set the session writing the release-readiness docs PR (lane E) to run on Opus 5.5 at high effort with no advisor, for the whole lane. |
| rr-advisor-rule-1 | 2026-11-15 | Operator: set which of the week's sessions carry an advisor; the week's rules restate it as: an Opus session carries a Fable advisor only for security work or a security design, and a Sonnet session may carry an Opus advisor. [§](#rr-advisor-rule-1--which-sessions-carry-an-advisor) |
| rr-wave-rules-1 | 2026-11-15 | Partly superseded by rr-advisor-rule-1. Arbiter: put the week's session roles, advisor rule and four standing process rules in force, each with caveats that only narrow it, for the operator to confirm on return. [§](#rr-wave-rules-1--the-weeks-process-rules-in-force-with-narrowing-caveats) |
| rr-opus-round-1 | 2026-11-14 | Spent. Operator: set the arbiter session to run on Opus 5.5 with a Fable advisor for the time being, the words coming by relay through the coordinator; the arbiter read this as one more fix round and one delta read on each of the two blocked plans (coordinator-roles part 1, and the first join plan). |
| rr-t13-92-disclose-1 | 2026-11-14 | Spent. Operator: asked that the gap in owed t13/92 be tracked as a known issue rather than disclosed on the tester or privacy pages; the arbiter kept it as owed item t13/92 and told the operator, who did not redirect it. |
| rr-t13-92-blocking-1 | 2026-11-14 | Spent. Operator: owed t13/92's Blocking line: fixed before the first public production release (a gate); the aim is a fix while the testing releases are still running (a goal, not a gate). The arbiter's reading: the beta and outside testers are not held on it. |
| rr-h6-1 | 2026-11-14 | Operator: ruled how H6, the export-compliance hypothesis, is answered; the release-readiness PRD's RR-Q02 carries the text. |
| rr-sunday-models-1 | 2026-11-14 | Partly superseded by rr-advisor-rule-1. Operator: accepted the proposed models for the sessions on the 2026-11-15 launch sheet. |
| rr-beta4-head-1 | 2026-11-14 | Operator: the tester disk image is built at the beta branch's head once the main-into-beta sync has merged, and is rebuilt at the release-readiness close if anything it builds from changed before the beta cut. [§](#rr-beta4-head-1--the-tester-disk-image-is-built-after-the-sync) |
| rr-astra-review-2 | 2026-11-14 | Operator: extending rr-astra-review-1, an independent review reads the coordinator-roles design's first two plans before they reach the operator for approval. [§](#rr-astra-review-2--an-independent-review-of-the-coordinator-roles-plans) |
| rr-astra-fix-author-1 | 2026-11-13 | Operator: when an independent review blocks a design plan, the reviewer writes the fixes into that plan's PRD, and a reader of another model family checks and commits them. [§](#rr-astra-fix-author-1--a-blocking-reviewer-writes-the-plan-fixes-another-model-reads-them) |
| rr-ios-suite-review-1 | 2026-11-13 | Spent. Operator: PR #851 got a medium-effort review on Opus 5.5 before its merge. |
| rr-astra-review-1 | 2026-11-13 | Operator: the join and compose designs get an independent review at two points: each plan before the operator approves it by name, and each trust-boundary PR at code-complete, with the merge held until it clears. [§](#rr-astra-review-1--independent-review-at-two-points-on-the-join-and-compose-designs) |
| rr-splice-guarded-1 | 2026-11-13 | Operator: inside a test-proof run, a throwaway weakening of a guarded root-app file is allowed as a class under five conditions, and does not count as an edit under rr-compose-q3-1. [§](#rr-splice-guarded-1--throwaway-weakenings-of-a-guarded-file-in-test-proof-runs) |
| rr-ios-suite-model-1 | 2026-11-13 | Spent. Operator: set the session building the iOS test-proof suite to run on Opus 5.5 at high effort with a Fable advisor. |
| rr-endpoint-design-2 | 2026-11-12 | Spent. Operator: the phone-endpoint spike's iPhone legs waited until W3's cutoff was done. |
| rr-endpoint-design-1 | 2026-11-12 | Operator: the phone-endpoint design (a phone app exposing an inference endpoint) lands as its own docs PR before its first spike, after W3's window, with its PRD marked not greenlit. [§](#rr-endpoint-design-1--the-phone-endpoint-design-lands-as-its-own-docs-pr) |
| rr-audit-read-1 | 2026-11-12 | Spent. Operator: owed t13/89's Blocking line: nothing for release; triaged at the release-readiness close; due before any mesh under one root can hold a member its owner does not control, other than a relay's coordinator. |
| rr-addr-check-4 | 2026-11-12 | Operator: committed public-infrastructure addresses and the seats' private domain are not scrubbed piecemeal; one owed item, t13/86, gated on the repository going public, with no history rewrite. [§](#rr-addr-check-4--public-infrastructure-addresses-are-scrubbed-at-the-public-flip) |
| rr-status-text-1 | 2026-11-15 | Spent. Operator: approved the wording of CLAUDE.md's Status sentence on the re-rooted fleet. |
| rr-lane-e-delta-1 | 2026-11-15 | Spent. Arbiter: ruled on the delta review round of the release-readiness docs PR that carries this fragment: five fixes accepted as worded, two worded by the arbiter, and three findings left unchanged with reasons. |
| rr-lane-e-r1-1 | 2026-11-15 | Spent. Arbiter: triaged the first review round of the release-readiness docs PR that carries this fragment: eight fixes accepted as worded, two changed, and one sentence of operator-approved text sent back to the operator. |
| rr-h6-text-2 | 2026-11-15 | Operator: approved a replacement for the first sentence of RR-Q02 in the release-readiness PRD; it partly supersedes rr-h6-text-1. |
| rr-h6-text-1 | 2026-11-15 | Partly superseded by rr-h6-text-2. Operator: approved the wording of RR-Q02 in the release-readiness PRD. |
| rr-join-q2-gate-2 | 2026-11-15 | Arbiter: the relay builder's slot fence, which makes the install gate and pruning take one per-slot lock, counts as a small addition under rr-join-q2-gate-1, on three conditions. [§](#rr-join-q2-gate-2--the-relay-builders-slot-fence-is-a-small-addition) |
| rr-fragment-mayedit-1 | 2026-11-15 | Arbiter: three builder PRs may each add one ledger fragment of their own under `docs/decisions/pending/`, for the rulings their commits name, with every row swept by the arbiter. [§](#rr-fragment-mayedit-1--three-builder-prs-carry-their-own-ledger-fragments) |
| rr-owed-overflow-1 | 2026-11-15 | Arbiter: with the release-readiness t13 owed directory full at 99 items, a new release-readiness owed item is filed by subject in the owning track's open directory. [§](#rr-owed-overflow-1--owed-items-file-by-subject-once-t13-is-full) |
| rr-r6-w3-gaps-1 | 2026-11-15 | Arbiter: the sixth gap W3 recorded, a behaviour rather than runbook text, is an owed item (t8/08); the other five are runbook gaps and need no owed item if the text fixing them lands before the beta cut. [§](#rr-r6-w3-gaps-1--w3s-gaps-five-runbook-gaps-and-one-behaviour-owed) |
| rr-dmg-bun-1 | 2026-11-15 | Arbiter: the macOS tester disk image is built with the bun version the repository pins, installed beside the newer local one, with the lockfile shown unchanged afterwards. [§](#rr-dmg-bun-1--the-tester-disk-image-builds-with-the-pinned-bun) |
| rr-root-keychain-name-1 | 2026-11-15 | Operator: the keychain service string through which the root app finds its key is renamed before outside testers get builds; the method is open (owed t13/98). |
| rr-ci-bun-integrity-1 | 2026-11-15 | Arbiter: release and CI builds install bun with no integrity check; a per-platform checksum pinned beside `.bun-version` is owed (t9/36). [§](#rr-ci-bun-integrity-1--buns-install-in-ci-has-no-integrity-check) |

### rr-hold-3 — the onboarding hold's end is asked again after the relay door's first run

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** superseded by rr-hold-4
- **Question:** The join plan recounted the sessions on the path that ends the hold on outside onboarding (owed t13/83): the phone-driven add, with the relay's submission door (where a mesh member submits a new member list to the relay). The count had grown since the figure given with rr-join-q3-1 on 2026-11-14, and none of it was measured. Keep the hold as ruled, end it without the door, or wait?
- **Decision:** Wait. The hold stays in force and no outside tester is onboarded. When the door's first run reports its form and costs, the end point, with or without the door, is put to the operator again. The arbiter's reading adds that the door's memory choice and any per-source limit come back at the same time.
- **Why:** The figures were all unmeasured. The operator did not pick the recommended option, which kept the hold exactly as ruled.
- **Supersedes:** rr-join-q3-1 (in part: the 2026-11-14 ruling's end point and its session figure); rr-compose-q8-3 (in part: the end point)

### rr-join-p1-h-1 — a re-join with a different member list is refused

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** A machine already holds the join's settings file, `join.toml`. The join is run again with a different member list. Replace the list, or refuse?
- **Decision:** Refuse. Under an existing `join.toml` a re-join never swaps the member list; the person leaves, then joins. Repairing the settings with the same list still works.
- **Why:** The operator took the arbiter's recommendation over the plan's own option. The arbiter noted that a list updated outside the command can still leave the settings stale.
- **Supersedes:** none

### rr-join-p1-f-1 — an older member-list file is refused

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** What happens when the join is given a member-list file older than the one already installed?
- **Decision:** It is refused and nothing changes. To proceed, the person exports the latest list from the phone and runs the join with that.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-p1-d-1 — the join's settings file sits next to config.toml

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-join-q1-dir-1 put the join's own settings file beside the root key and member list, in the mesh trust directory. Keep that location, or move the file next to `config.toml`?
- **Decision:** Next to `config.toml`, as `<state_dir>/join.toml`, judged under `config.toml`'s custody rule.
- **Why:** The operator picked the recommended option: it reuses a custody rule that already exists, so Windows needs no new read path.
- **Supersedes:** rr-join-q1-dir-1 (in part: the file's place beside the root key and member list)

### rr-join-p1-c-1 — no relay picker without a typed mesh table, in the first build

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The app's relay picker relies on a mesh table typed into `config.toml`. A machine set up by the join has none. What does the first build do?
- **Decision:** Show a corrected message and leave the picker unavailable until such a table exists. A picker that works without it is owed work, t13/97.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-p1-b-1 — the join's settings file records its root

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Should the join's settings file say which root it belongs to?
- **Decision:** Yes. When the recorded root is not the installed one, the daemon refuses to start, before it contacts any peer.
- **Why:** The operator picked the recommended option; it costs one more field.
- **Supersedes:** none

### rr-join-p1-a-1 — typed entries cannot hide the join's coordinator

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** A machine set up by the join may also have coordinator entries typed into its config. Which take effect?
- **Decision:** The join's coordinator is used, coordinator by coordinator, unless the same machine is also typed into the config. Stale typed entries cannot hide it.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-p1-approve-1 — the first join plan's normative wording is approved by name

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The first join plan, which adds the settings file `join.toml`, proposes normative wording: invariant paragraphs on its launch defaults and on a same-root re-join, smaller edits to the mesh and Windows custody text, and two CLAUDE.md headlines. Is that wording approved?
- **Decision:** Approved by name, at the head `e1196670` (its PRD's sha256 `95f6b7b23788…`) of the design for joining a machine to a mesh from the phone, after an independent review cleared it with its corrections folded in. No file changes now: the text lands with the follow-up join build, whose commits are checked against these exact words. Not covered: the second plan (the relay's submission door), the relay pane's copy, the designs of the install record and the early exclusion, and any text changed after `e1196670`.
- **Why:** The approval rested on the exact paragraphs and headlines as presented, the independent review's clear result, and a stated rollback limit: a daemon from before the change ignores `join.toml`.
- **Supersedes:** none

### rr-join-base-approve-1 — the base rule for join and leave is approved by name

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The join design proposes a base rule, as an invariants paragraph and a CLAUDE.md headline: join, leave and daemon startup take one shared exclusion before reading or changing anything; the base join refuses a machine whose root is already installed and uses the default trust paths; leave removes only files it can prove the join owns. Is that wording approved?
- **Decision:** Approved by name, at the head `e1196670` (its PRD's sha256 `95f6b7b23788…`) of the design for joining a machine to a mesh from the phone. No file changes now: the text lands with the first join build, whose commits are checked against these exact words.
- **Why:** The approval rested on the exact text as presented and the independent review's clear result.
- **Supersedes:** none

### rr-join-g-paths-1 — join and leave use only the default trust paths

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** What do join and leave do on a machine whose config sets a custom path for the mesh trust files?
- **Decision:** They refuse. Neither command touches anything outside `<state_dir>/mesh/`.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-g-owns-1 — leave removes a later member list from the same root

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Routine updates replace the member list the join installed. Can leave still remove it?
- **Decision:** Yes, when the root the join recorded signed the current list at the join's location. A later copy from that root counts as something the join installed.
- **Why:** The operator picked the recommended option, so leave keeps working after updates.
- **Supersedes:** none

### rr-join-e-1 — for now, the person stops the daemon before join or leave

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the first build of join and leave stop the daemon by itself, or ask the person to?
- **Decision:** The first join build asks the person to stop it. A form that needs no manual stop is owed usability work with a plan of its own, t13/96.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-signed-names-holder-1 — no Proxenos box reads machine names

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** For the later plan on signed machine names: who may read them?
- **Decision:** No box that Proxenos runs. The later plan sizes two ways of keeping that true, the names staying among the person's own machines or being encrypted to the members with the hosted coordinator only carrying them, and the operator picks with the figures in hand. This is a stance for that plan, not an approved format.
- **Why:** The operator picked the recommended option, after asking whether the names could be encrypted as well as signed; that question became one of the two ways the plan sizes.
- **Supersedes:** none

### rr-signed-names-rename-1 — signed machine names can be renamed

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** For the later plan on signed machine names: is a name fixed when the machine is added, or can it change?
- **Decision:** It can change. Renaming on the phone is itself a signing act, producing a new name record, and the signed name always equals what the phone calls the machine. A stance for the later plan; ADR 0030's decision 6 stays as it is unless such a plan is approved by name.
- **Why:** The operator picked the recommended option; the cost is one more signing at each rename.
- **Supersedes:** none

### rr-signed-names-when-1 — signed machine names wait for the release work

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** A mesh's machines do not share each other's names. Is a plan for signed names written now?
- **Decision:** No. The survey and these answers are recorded; the plan comes after the release work, and nothing is built before public release.
- **Why:** The operator picked the recommended option, which keeps the design session on its two coordinator plans.
- **Supersedes:** none

### rr-join-rebuild-1 — moving to a new root is leave, then join

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The join design refuses a machine that already trusts one root: to move it to a different root, the person runs leave and then join, two commands per machine when a mesh is rebuilt. Should one step be enough?
- **Decision:** Keep the two steps. The one-step rebuild is tracked as usability work for restore and rebuild, owed t13/93, and does not block public release. The one-step form is neither designed nor sized now, and this ruling does not approve the join plan's text.
- **Why:** The operator treated it as a usability cost to track, not a blocker.
- **Supersedes:** none

### rr-join-q2-rate-1 — no per-mesh charge at the submission door

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** How is the relay's submission door (where a mesh member submits a new member list to the relay) protected against a flood of submissions?
- **Decision:** No charge per mesh: only the existing box-wide connection cap and read deadline. In the relay builder's first run, the cost to the relay on the same box of many refused submissions is measured. Only if that cost matters does a limit per source address come back, as a separate question that carries its privacy cost.
- **Why:** The operator picked the recommended option; a per-source limit has a privacy cost, so it is weighed only against a measured need.
- **Supersedes:** none

### rr-join-q2-mem-1 — the submission door's memory of strangers is measured first

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The transport of the relay's submission door (where a mesh member submits a new member list to the relay) keeps records of the strangers it turns away. Bound that memory before the door serves, or accept its growth?
- **Decision:** Measure, then choose. The relay builder's first run measures one record's size and the growth when fresh keys keep trying, and tests a mechanism that closes and rebuilds. With those numbers the operator chooses between a bound before serving and accepting the growth. Until then the door serves nowhere, and the matching sentence in the ADR amendment stays open.
- **Why:** The operator accepted the arbiter's recommendation to choose on measured figures.
- **Supersedes:** none

### rr-join-q2-secreview-1 — a security review before the submission door runs anywhere

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the listener of the relay's submission door (where a mesh member submits a new member list to the relay) get a security review of its own?
- **Decision:** Yes. Once the builder's PR is code-complete, a dedicated security review reads the listener's code, before the door is enabled on any relay, the beta relay included. The independent review at code-complete still happens as well.
- **Why:** The operator picked the recommended option, which lengthens the path the hold on outside onboarding waits on.
- **Supersedes:** none

### rr-join-q2-gate-1 — the install-gate change covers both paths

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the install-gate change cover only the relay's submission door (where a mesh member submits a new member list to the relay), or the existing publish path as well?
- **Decision:** Both. The door and the existing publish path each make their final decision, pruning included, as one step. It is the largest of the builds, unsized, and it changes a path that works today, so it needs tests of its own. If the builder finds it is more than a small addition, it returns to the operator.
- **Why:** The operator picked the arbiter's lean; neither the plan nor the independent reviewer recommended an option.
- **Supersedes:** none

### rr-join-q2-when-1 — only the join step submits, once

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** When does a joining machine submit to the relay's submission door (where a mesh member submits a new member list to the relay)?
- **Decision:** Only from the join step, and only once; the daemon itself never submits. If the submission fails, the join still stands, and the person is shown the by-hand copy to make and a command to retry.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-q2-form-1 — both forms of the submission door are tried first

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The relay's submission door (where a mesh member submits a new member list to the relay) could share the coordinator's identity, an untested idea that conflicts with the rule that a keyless member only coordinates, or have a key of its own, as the spike ran it. Which?
- **Decision:** Try both, then decide. The relay builder's first run covers both forms across the plan's test matrix. The operator then chooses with those results in hand, together with the first read of the coordinator-roles design, and only then are the ADR amendment and invariant wording approved. The builder may start now; nothing normative changes yet.
- **Why:** The operator picked the recommended option, choosing on results.
- **Supersedes:** none

### rr-join-q2-who-1 — only listed members may submit

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Who may submit a member list to the relay's submission door (where a mesh member submits a new member list to the relay)?
- **Decision:** Only a machine that the mesh's member list names.
- **Why:** The operator picked the recommended option. The door's ADR amendment and invariant text are not approved here; they come back later (rr-join-q2-form-1).
- **Supersedes:** none

### rr-join-q1-dir-1 — the join's settings become a file the join owns

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** partly superseded by rr-join-p1-d-1
- **Question:** The join plan proposed writing the join's settings into `config.toml`, which would give that file a second writer. Other tools handle the same problem in three ways: refusing until a reset, keeping a file of their own beside the person's, or writing a marked block into the person's file. Which does the join follow?
- **Decision:** A direction for the plan to return with, not an approval of any text. The settings write goes back to the join design (how a new machine joins a mesh from the phone) and returns as a small file the join owns, beside the root key and the member list. The daemon reads it beneath `config.toml`, so anything the person typed still takes precedence; a new join replaces the file and leave deletes it. The app remains `config.toml`'s only writer, and the proposed wording naming two writers is not approved. The rest of the machine's join step may start meanwhile. rr-join-q1b-1 and rr-join-q1b-2 still govern what the join may write.
- **Why:** The operator preferred the join-owned file because it is right by construction.
- **Supersedes:** rr-join-q1c-1; rr-join-q5-1 (in part: the 2026-11-13 ruling's settings write into `config.toml`)

### rr-join-q1b-2 — an entitlement address on a built-in ring must be that ring's

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-join-entitlement-1, any address outside the built-in list is shown and confirmed. The join plan proposed narrowing that for built-in rings. Accepted?
- **Decision:** Accepted. If an entitlement address is passed as an argument for a built-in ring, it has to match that ring's own address, or nothing is written. Confirmation by typing still applies to a person's own relay running its own entitlement service.
- **Why:** The operator picked the recommended option.
- **Supersedes:** rr-join-entitlement-1 (in part: a built-in ring's address given as an argument)

### rr-join-q1b-1 — mixed rings or missing coordinates stop the settings write

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The relays the join would select might sit on two rings, the coordinator's relay might be on no ring while another is on one, coordinates might be missing, or the coordinator's relay might be deselected. What does the settings write do then?
- **Decision:** It writes nothing. It lists what it could not resolve along with the lines to enter by hand, and it never alters relay selection.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-q4-1b — the basic tier's by-hand copy waits for that tier

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** A box on the basic relay tier (the tier ADR 0028 calls free, whose voucher is BASIC) keeps no member list, so a mesh on it still needs one by-hand copy at each add. Address it now?
- **Decision:** No. It stays an open question on that tier's track, settled when the tier's build gets there; nothing is designed or written now.
- **Why:** None recorded.
- **Supersedes:** none

### rr-windows-join-1 — a Windows install path is owed, not a hold condition

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows nothing installs the daemon or starts it as a service. Does the hold on outside onboarding (owed t13/83) wait for that?
- **Decision:** No; the hold is unchanged. A Windows install and service path is owed as t13/90, with its own plan, and must exist before any Windows tester is admitted. The join step is still built and tested on Windows.
- **Why:** The operator picked the recommended option, since this beta has no Windows testers; the path can still be added to the hold later.
- **Supersedes:** none

### rr-join-delivery-1 — grant bindings travel member to member first

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** In the later delivery plan, how do grant changes reach a mesh's members?
- **Decision:** The plan considers members handing grant bindings to one another before any other route. Each change still needs one copy made by hand to one member. Nothing is built by this ruling.
- **Why:** The operator picked the recommended option: grant bindings never pass through company machines, consistent with how relay data is handled.
- **Supersedes:** none

### rr-join-grants-1 — grants at add wait, with one composer

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** When does work on grants at add begin, and what composes the grant set?
- **Decision:** It begins after the phone-driven add, the path the hold on outside onboarding waits on, has shipped. The phone's compose engine then builds the complete replacement grant set, so only one composer exists. The host-side spike still exercises both grant cases, to show early how large the rule change is. Until then, machines that enforce grants keep getting them from the desktop.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-join-entitlement-1 — the join knows Proxenos's own entitlement addresses

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** partly superseded by rr-join-q1b-2
- **Question:** How does the join step learn which entitlement service a joining machine should use?
- **Decision:** A direction for the settings-write plan: the join step carries Proxenos's own entitlement address for each ring, and shows any other address for the person to confirm.
- **Why:** The operator picked the recommended option, under which the usual case needs no judgment. Its stated costs: a few addresses compiled into the daemon, contrary to a recorded choice that such names live only in config, and a new daemon release whenever an address changes.
- **Supersedes:** none

### rr-join-envelope-1 — lighter protections for join files now

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Join files may travel between devices over channels the person already uses, mail among them. Are they sealed in an envelope?
- **Decision:** Not yet. The first build has three lighter measures: the screens tell the person what a service retains, the grant set is left out of the default join files, and an end-to-end encrypted channel the person already uses is acceptable. A sealed envelope is decided after the first attended add.
- **Why:** The operator picked the recommended option: whether an envelope is worth it depends on how often people actually use mail, and nothing permanent is added in the meantime.
- **Supersedes:** none

### rr-join-installed-1 — a joined machine confirms its install with a short code

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** How does the phone learn that a machine has finished installing what the join sent it?
- **Decision:** A join code and a pending list. Once its install finishes, the machine shows a short code, which the person types on the phone. If that never happens the add remains pending, and each later request asks the person to keep or remove the machine. No extra transfer and no guarded edit are needed; the phone stores one new file.
- **Why:** The operator picked the recommended option, which pairs a typed code with a fail-safe for a skipped step.
- **Supersedes:** none

### rr-join-importer-1 — tester builds restrict the request importer

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** The root app can import a request composed elsewhere and sign it. What may tester builds import?
- **Decision:** In tester builds, an imported request that adds a machine or changes any member's keys is refused, while renewals, relay changes and grant sets can still be imported. Development builds keep the whole importer for the runbooks. The end state removes the importer.
- **Why:** The operator picked the recommended option. Its stated cost: tester and development builds then sign different things, and only a test and review keep that difference in check.
- **Supersedes:** none

### rr-join-q6-1 — the first build prints peer entries to paste

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** On a mesh without a relay, how does a newly joined machine know which machines to dial?
- **Decision:** In the first build, the join step prints an entry for every existing machine, for the person to paste. A plan for deriving peers from membership is written and comes back to the operator.
- **Why:** The operator picked the recommended option: deriving peers changes how a machine chooses whom to dial, which deserves its own plan.
- **Supersedes:** none

### rr-join-q5-1 — the settings write is planned now (2026-11-13); the fingerprint prompt shows nothing until typed (2026-11-14)

- **Date:** 2026-11-13
- **Decided by:** operator (both rulings)
- **Status:** partly superseded by rr-join-q1-dir-1
- **Question:** 2026-11-13: should the first build's join step write its settings itself, or only print them? 2026-11-14, a separate question recorded under the same id: what does the machine display at the fingerprint prompt of rr-join-q2-1?
- **Decision:** 2026-11-13: plan the write now, so the first build can include it. It changes the config file's enumerated write surface, a normative change approved only when the plan returns, and the settings are still printed too. 2026-11-14: the machine asks for the sixteen characters shown on the phone and reveals nothing of its own until they match; a mismatch only says that it did not match. Afterwards it may display its fingerprint. The argument for an unattended install remains.
- **Why:** 2026-11-13: the operator took the arbiter's recommendation, which was not the design session's. 2026-11-14: the operator picked the recommended option, which added nothing to the size and kept the two accepted limits.
- **Supersedes:** rr-join-q2-1 (in part: the 2026-11-14 ruling on the fingerprint prompt's form)

### rr-join-q4-1 — the by-hand copy stays in the first build; a relay rule is planned

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** On a mesh with a relay, each add needs one by-hand copy of the new member list to an existing member. Does the first build remove that, and how?
- **Decision:** The first build keeps the copy. A plan is written for a relay rule that would remove it, amending ADR 0028's decision 7: gated by a voucher, using a file that verifies itself, and putting no network code into the root app. It comes back to the operator. An upload from the phone is not planned. The following day's ruling on Q4 is a separate entry, rr-join-q4-1b.
- **Why:** The operator picked the recommended option: the relay rule needs no network code in the root app and works the same on iOS and Android.
- **Supersedes:** none

### rr-join-q3-1 — the first build has no camera (2026-11-13); the onboarding hold stands (2026-11-14)

- **Date:** 2026-11-13
- **Decided by:** operator (both rulings)
- **Status:** partly superseded by rr-hold-3; rr-hold-4
- **Question:** 2026-11-13: does the first build compare the two devices with a camera, and may a scan inside the app replace the words? 2026-11-14, a separate question recorded under the same id: does the hold on outside onboarding (owed t13/83) stand as ruled under rr-compose-q8-3?
- **Decision:** 2026-11-13: the first build uses the share sheet and paste, and always requires the words. The first attended add shows what choosing the words costs a person; the choice between the two camera forms, and whether an in-app scan may replace the words, is made after that. 2026-11-14: the hold stands as ruled, ending once slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and the path with the relay's submission door (where a mesh member submits a new member list to the relay) have both shipped. Two exceptions remain (where outbound UDP is blocked, and where the mesh uses a basic-tier relay), and the coordinator-roles design (where a mesh's coordinator runs, and what a member with no capability key may do) sits outside the hold. Should the door's first run fail or its form change, the question comes back.
- **Why:** 2026-11-13: the operator picked the recommended option, keeping the first build small because outside onboarding waits on it. 2026-11-14: the operator picked the recommended option; the session count given with it was unmeasured, and later proved stale (rr-hold-3).
- **Supersedes:** none

### rr-join-q2-1 — each device reads the other at every add

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** partly superseded by rr-join-q5-1
- **Question:** At an add, how do the joining machine and the person's phone confirm each other?
- **Decision:** Each comparison requires reading the other device: at every add, the person picks eight words on the phone and types sixteen characters on the machine. For an unattended install, the typed fingerprint can be passed as an argument.
- **Why:** The operator picked the recommended option, under which no one gets through without reading. It has the most steps per add and can be reversed in a later build.
- **Supersedes:** none

### rr-join-idea-5 — the join plan answers the one-app question

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** A join that moves files over the network would put network code near the root app, which is bounded today. Could that networked part live in its own process within the same app, passing only a file to the process that signs?
- **Decision:** The join plan must answer that question. The preferred end state is a single app that both admits new machines and manages the root; the plan keeps them together by default and separates them only where the concerns cannot be met otherwise.
- **Why:** The operator weighed the tradeoffs and favoured one app, provided the concerns are addressed.
- **Supersedes:** none

### rr-join-idea-3 — the join plan weighs both carriers and counts the apps

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Two ways of getting join files to and from the phone had been raised: a networked companion app that hands the root app a file, or a direct device-to-device transfer to the phone. Which does the join plan consider?
- **Decision:** Both. The bar is the ease of a direct nearby transfer, with the signing done on the phone. For each option, the plan states the number of apps someone must install to add a machine.
- **Why:** The operator's main concern is a join that requires two apps.
- **Supersedes:** none

### rr-compose-scope-2 — composing renewals and relay edits on the phone is the next slice

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** partly superseded by rr-phone-compose-plan-1
- **Question:** Renewals and relay edits are still composed on the desktop and imported into the root app. Where does doing them on the phone belong?
- **Decision:** In the next slice of phone-side compose, once adding the relay has shipped. It has no size until that track plans it.
- **Why:** The operator picked the arbiter's recommendation; the design session had made none. It keeps the hold's path short and commits to the work on which removing the importer (rr-join-importer-1) depends.
- **Supersedes:** none

### rr-compose-q8-3 — the onboarding hold ends with slice A and a by-hand-free add on a managed relay

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** partly superseded by rr-hold-3; rr-hold-4
- **Question:** rr-compose-q8-1 holds outside onboarding until the full phone-driven add exists. Three readings were sized, each an unmeasured first estimate: (A) the first build with the settings write, which still leaves one by-hand act; (B) adding the relay rule, so that a managed relay needs no by-hand file or config step; (C) B plus grants for machines that enforce them. Which one ends the hold?
- **Decision:** B. The hold, owed t13/83's, ends when slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and path B of the join design (how a new machine joins a mesh from the phone) have both shipped, so that a machine can be added from the phone to a mesh on a managed relay with no step done by hand. Neither grants nor meshes without a relay are conditions.
- **Why:** The operator picked the recommended option, as the reading closest to what testers will do: they use the managed relay and default machines.
- **Supersedes:** rr-compose-q8-1 (in part: what "the full phone-driven add" means for the hold)

### rr-compose-q3-1 — guarded-file edits come to the operator one by one

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Phone-side compose and the join design will need edits to the root app's guarded files and its bounded-egress guard script. Approve such edits as a class, or individually?
- **Decision:** Individually. Each edit to a guarded file or the guard script reaches the operator as its own plan, with the exact lines and why, and lands as a reviewed exact change. Compose may read a presented file without any guarded edit, if the host spike shows that it can. So far only the pinning clause of rr-compose-q6-1 is approved by name. Two edits are directed but not yet approved, each returning as a plan: the coordinator without a capability key (rr-compose-q4-1), and a single signing that covers grants for a machine being added (rr-compose-q9-1).
- **Why:** The operator picked the recommended option: one extra question per edit, and the guarded files remain the app's security claim.
- **Supersedes:** none

### rr-compose-q11-1 — slice A accepts the named-list limit; the join design closes it

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) could sign a request against a member list the phone has never installed. Accept that limit?
- **Decision:** For slice A only. It ships with the named list, storing no extra state and making no guarded edit. The join design (how a new machine joins a mesh from the phone) must close the gap before a machine can be added, for instance by learning what is installed.
- **Why:** The operator picked the recommended option; scoping it to slice A means it is looked at again.
- **Supersedes:** none

### rr-compose-q8-2 — no interim desktop compose option

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Should `mesh-root` gain an interim option, so an outside tester can be helped by hand before the phone path exists?
- **Decision:** No. If an outside tester is helped by hand before then, the key step is done on the tester's own machine during that session, and no stopgap tool is written.
- **Why:** The operator picked the recommended option. It can be reversed: the option could still be built if a tester turns up.
- **Supersedes:** none

### rr-compose-q8-1 — outside onboarding waits for the phone-driven add too

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** partly superseded by rr-compose-q8-3
- **Question:** Owed t13/83 holds outside-tester onboarding. Does the hold end with slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) alone, or also wait for the phone-driven add from the join design (how a new machine joins a mesh from the phone)?
- **Decision:** It also waits for the phone-driven add, so testers begin with the whole flow, and it has no end date until the join design is planned and sized. As t13/83 says, the operator is exempt, as are the early testers the operator onboards personally. rr-compose-path-3 and t13/85 do not change. The arbiter brings the gate back once the join design is sized.
- **Why:** The operator chose this over the arbiter's recommendation, which was slice A alone, so that testers start with the full flow.
- **Supersedes:** none

### rr-compose-q7-1 — one Rust definition of the request format, with a Swift encoder

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Both the phone and the Rust tools handle compose requests. Where is the format defined?
- **Decision:** Once, in Rust, with test vectors committed beside it. The first iOS build includes a small Swift encoder held to those vectors, the same arrangement the subscription bind message uses.
- **Why:** The operator picked the recommended option because it ships soonest; there are two implementations until iOS adopts the shared crate.
- **Supersedes:** none

### rr-compose-q6-1 — a built-in relay constant per ring, with a manual fallback

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** When adding the relay, how does the phone learn the Proxenos relay's address and its coordinator's identity?
- **Decision:** From a constant built into the app for each ring, with a presented file as the manual fallback until an app update follows a relay change. This approves one named edit to the guard script: a clause in `ios/tools/assert-bounded-egress.sh` pinning that file's relay addresses and nothing else, shown to fire. It approves no other guard edit.
- **Why:** The operator picked the recommended option: a single tap, and no one has to compare a 64-character id by eye. The constant can be taken out in a later build.
- **Supersedes:** none

### rr-compose-q5-1 — join files travel through the share sheet, with required checks

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** How do join files get between the phone and a new machine?
- **Decision:** A direction and an input to the join design (how a new machine joins a mesh from the phone): the system share sheet carries them, so mail covers an iPhone paired with a Windows machine. Both comparisons, the machine's eight words checked on the phone and the root's fingerprint checked on the new machine, become required steps. The root app registers its file type. The join design weighs and sizes a camera scan and an upload to the coordinator, each decided separately. The root app's signing process gains no network sender; whether the app may carry a separate networked process is not decided here (rr-join-idea-5).
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-compose-scope-1 — adding a machine and moving files move to the join design

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Two of phone-side compose's planned slices, adding a machine and how files travel between devices, overlap the join design (how a new machine joins a mesh from the phone). Where do they belong?
- **Decision:** Entirely in the join design. Phone-side compose keeps slice A (adding a Proxenos relay and its coordinator to a mesh from the phone) and the compose engine.
- **Why:** The operator picked the recommended option, so that a single design covers the machine's key, the phone's screens, grants and file transport. Slice A keeps its size; the moved slices remain unsized and undated until the join design is planned.
- **Supersedes:** none

### rr-compose-q9-1 — grants move into the add-a-machine design

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Do phone-side compose's first steps include grants?
- **Decision:** Adding the relay ships first and carries no grants. Grants are folded into the design for adding a machine: templates, a single signing that needs a rule change in a guarded file, and delivery, each coming back as a plan. The same day it was clarified that only grants whose seat is the new machine need that rule change. An input for that design, not a ruling: the machine's name could be set on the same phone screen that adds it.
- **Why:** The operator chose to design grants together with adding a machine, and noted that the name could be set in that same step; the cost is that adding a machine waits for that design.
- **Supersedes:** none

### rr-compose-q4-1 — a phone-composed mesh aims for a coordinator with no capability key

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-compose-path-3, no coordinator capability key may reach a company machine. Which mechanism does a mesh composed on the phone use?
- **Decision:** The target is a coordinator holding no capability key. It returns first as a plan, surveying every place on seats and relays that uses a member's capability key, then lands as a single reviewed change to the signing files. Should the survey turn up a blocker, the fallback is a key the phone creates and then discards. The arbiter's reading: rr-compose-path-3 still applies meanwhile, and t13/85's close text follows whichever mechanism is chosen.
- **Why:** The operator picked the recommended option: only that form can be verified from the mesh itself. Once testers' meshes depend on it the rule change is hard to undo, so the plan comes first.
- **Supersedes:** none

### rr-compose-q10-1 — a new machine creates its own capability key

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Today the composer creates a new member's keys. Should a new machine create its own capability key instead, and where is that designed?
- **Decision:** Yes. The machine creates its key and shows its public identity as eight words to compare, so no private key leaves it. A plan in the join design (how a new machine joins a mesh from the phone) reverses the recorded choice in the key-file code, consistent with rr-join-idea-6.
- **Why:** The operator picked the recommended option. Its cost: the join design session grows, and it had no plan or size yet.
- **Supersedes:** none

### rr-compose-path-3 — no outside tester's mesh while a company machine could hold its coordinator's key

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone-side compose design noted how the system works as built, not a defect: a relay's coordinator is an ordinary member of a tester's mesh; a member holding a capability key can sign requests in its own name, which a seat serves (an audit-log read among them); and today the composing machine creates that key. No outside tester's mesh exists yet. What rule applies until the compose design's questions are ruled?
- **Decision:** Until those questions are ruled, no outside tester's mesh is composed, hand-held first testers included, unless its coordinator's capability key is created and destroyed on the tester's own machine and never reaches a company machine. Owed t13/85 tracks it, as a privacy item gated on the first outside tester's mesh.
- **Why:** The operator agreed with the arbiter's recommendation, and confirmed that the agreement covers the clause about a company machine.
- **Supersedes:** none

### rr-compose-path-2 — phone-side compose runs in parallel, as a PRD

- **Date:** 2026-11-11
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-compose-path-1 scheduled phone-side compose after W3, plan first. Must it wait?
- **Decision:** No. From 2026-11-12 the phone-side compose design runs alongside W2 and W3, and what it produces is a PRD. rr-compose-path-1's other items stand, as does t13/83's Blocking line.
- **Why:** The operator wanted the phone-based design to move in parallel.
- **Supersedes:** rr-compose-path-1 (in part: its timing, after W3)

### rr-coord-p1-split-2 — the fail-closed choices remain part of coordinator-roles part 1

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** A second independent read of coordinator-roles part 1 (the rule for mesh members with no capability key) came back blocking. A report on separability found that the fail-closed choices H, I and J could ship first as a hardening item of their own across the mesh, since the removal race they close exists in every released build; part 1 would then need to state a behavioural contract and extend its rule to cover key presence directly. Should H, I and J come out of part 1?
- **Decision:** No: they stay in part 1, as one document under one approval.
- **Why:** The operator gave no reason, choosing against the arbiter's recommendation to split. The case stated in the picked option: a single document leaves no later rule-extension step to forget, at the cost of a long document whose approval waits on clean H, I and J choices.
- **Supersedes:** none

### rr-coord-p1-fix3-2 — the reviewer writes the fail-closed options as proposed choices

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** rr-coord-p1-failclosed-1 sets fail closed as the direction for the two open places in coordinator-roles part 1 (the rule for mesh members with no capability key), with no shape chosen. How does the fix round handle the fix form?
- **Decision:** No picker re-poses it. The third fix brief is amended so that the independent reviewer weighs the ways of failing closed and sets each out as a lettered proposal carrying its warrant, covering both open places and keeping the option to shelve. The arbiter gathers the warrant's facts separately. The same handling applied again in the fourth fix round.
- **Why:** The operator's direction already answered the question of form, so a picker would ask nothing new; the operator judges the shapes once their warrants exist.
- **Supersedes:** none

### rr-coord-p1-failclosed-1 — fail closed is the direction for the two open places

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Coordinator-roles part 1 (the rule for mesh members with no capability key) leaves two places open: a seat serving incoming requests, and the first use of an outbound connection. Which way do they fail?
- **Decision:** A direction, not a shape: both fail closed. Before the operator chooses a shape, the candidate ways of failing closed are evaluated and presented with a warrant covering what is exposed today, to whom, and how a forgotten step fails under each.
- **Why:** The operator wanted fail closed as the direction but did not yet have enough to judge between shapes.
- **Supersedes:** none

### rr-coord-p1-f-2 — the keyless refusal is a dial hook plus closing its own connections

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-coord-p1-f-1 a keyless machine refuses its own non-coordination dials. A hook sees every new outgoing dial, but SSH and the agent reuse connections already open, which never pass that hook. Which form?
- **Decision:** A hook on every new outgoing dial, plus closing the connections the machine itself dialled when it loses its own key. As posed, the option failed closed everywhere, cut calls in flight when a machine lost its key, and might add a second permanent close reason. A later read found one place where a forgotten step fails open, which led to rr-coord-p1-failclosed-1. Like the other part 1 picks, this is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-coord-p1-d-1 — what a keyless refusal says on the wire and in the log

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** When a peer becomes keyless, what do the seat's log, a refused handshake and a refused dial say?
- **Decision:** The seat's own log gains one new close reason for a connection ended because its peer became keyless; the peer itself learns only that it is no longer in. A refused handshake carries its own reason text in place of the not-a-member text. A refused dial gives the unreachable answer it gives today. Typed messages at the door may come later. This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator chose it after asking when a peer becomes keyless, which the arbiter answered from the compose design.
- **Supersedes:** none

### rr-coord-p1-e-1 — a new denial reason for a missing capability key

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** When a request is refused because a member has no capability key, does its audit row reuse the not-a-member reason or get one of its own?
- **Decision:** One of its own, so that the audit row names the real cause. Because the reason sets are append-only, it is permanent. This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the recommended option, accepting a permanent new reason and a mechanical change through the registry.
- **Supersedes:** none

### rr-coord-p1-g-1 — the keyless check is per operation

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** If a grant names a keyless peer, is the whole grant refused, or only the operations that involve that peer?
- **Decision:** Per operation. The request is refused when either the enforcing seat or the peer the operation names is keyless, and keyed peers on the same grant keep their access. This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-coord-p1-f-1 — a keyless machine refuses its own non-coordination dials

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Does a machine without a capability key refuse its own outgoing dials, and which?
- **Decision:** It refuses every dial of its own that is not for coordination, on demand and in the background alike, so the rule holds at both ends of a connection. The plan checks a form that enforces this in one place (rr-coord-p1-f-2). This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the recommended option, which makes the rule hold on both sides.
- **Supersedes:** none

### rr-coord-p1-b-1 — a seat accepts nothing a keyless member starts

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Is there any case in which a seat accepts something started by a keyless member?
- **Decision:** None. This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the option that both the plan and the arbiter recommended.
- **Supersedes:** none

### rr-coord-p1-a-1 — the keyless-member rule is on by default at every endpoint

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Does the keyless-member rule apply at every endpoint unless it opts out, or only at endpoints that opt in?
- **Decision:** Every endpoint, unless it opts out; and every membership check must state its keyless answer explicitly, with no default. This is a choice among the plan's proposed options, not approval of its normative text, which returns for approval by name.
- **Why:** The operator picked the recommended option, after making the point that before there are customers, the cost of a change does not count against making it correct. The arbiter's reasoning: opting in fails open if someone adds an endpoint and forgets it, while opting out fails closed when an exemption is forgotten.
- **Supersedes:** none

### rr-coord-roles-backup-1 — the coordinator-roles design branch is backed up only

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** spent
- **Question:** May the working branch of the coordinator-roles design (where a mesh's coordinator runs, and what a member with no capability key may do) be pushed to the project's private remote?
- **Decision:** Yes, after each commit, as a backup only: no PR is opened from it and nothing is merged.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-coord-default-1 — a plan for a coordinator running by default

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Should every daemon run a mesh coordinator by default?
- **Decision:** A direction for a plan: the daemon runs a coordinator unless a host turns it off. The plan measures session and polling costs at a few mesh sizes, adds a test, missing today, of two coordinators running at once on different epochs, and changes the reversibility line in ADR 0020. It comes back with its warrant, exact text and size, and is not part of the first phone slice. The operator also gave inputs for the plan, which are not rulings: defaults should work well with few settings; perhaps one setting saying whether a host is usually on; perhaps a cap of two or three coordinators per mesh, since larger numbers are untested.
- **Why:** The operator asked for the direction to be recorded.
- **Supersedes:** none

### rr-keyless-census-2 — the iPad test mesh is checked too

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-keyless-census-1 asks for the meshes' members to be checked. Which meshes does that cover?
- **Decision:** The iPad test mesh as well as the house mesh (the maintainer's own machines). The arbiter's reading: outside testers will use the beta relay ring, which has no member list of its own and no tester mesh yet while the hold on outside onboarding (owed t13/83) stands, so the test mesh is the mesh to check on that side. Outcome: on its last recorded member list, all four test-mesh members had a key.
- **Why:** The operator expected the test mesh's members to have keys, and wanted it checked anyway.
- **Supersedes:** none

### rr-keyless-census-1 — a census of members without a capability key

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Coordinator-roles part 1 (the rule for mesh members with no capability key) has seats refuse such members. Today a daemon without a capability key works as an ordinary seat, so it would lose access; nobody had counted how many exist, and the choices on part 1 had been put to the operator without mentioning it. What first?
- **Decision:** Check the members and give a key to any that lack one. The arbiter's reading adds: a machine meant to act as a seat is keyed and re-signed before peers receive the build carrying the rule; this permits the check only, not any remote command, and a re-sign is a ceremony that stays the operator's; the part 1 choices stand. Outcome: all five members of the house mesh had a key (measured), nothing needed keying, and the census became a precondition in the build's kickoff.
- **Why:** The operator gave the direction after a note from a second session, which the operator passed on, pointed out the consequence the choices had left unstated.
- **Supersedes:** none

### rr-keyless-a-1 — a member without a key is written with the field omitted

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** How does the phone write a member without a capability key into the requests it emits?
- **Decision:** It leaves the field out, rather than writing an empty string.
- **Why:** The operator picked the recommended option: the request format's Rust definition, which the phone's encoder follows, already defaults to it, decoding accepts either form, and no guarded line changes.
- **Supersedes:** none

### rr-w3-home-1 — the house mesh keeps the production profile

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Before W3, the operator wondered whether the house mesh (the maintainer's own machines) should instead live on the beta relay as a separate mesh, rather than under the production app. Where does the house mesh go?
- **Decision:** It stays on the production profile, on the hosted relay fsn1 for now. A later relay is already gated by owed t13/64.
- **Why:** W3's analysis, given with the question: the beta relay would work, but would mean no W3 that day, and the runbook's W3 profile is production.
- **Supersedes:** none

### rr-w2-plan-25 — the production entitlement log is archived until the release

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** W2's step 7 counted the stopped production entitlement container's log on the box, before the container was recreated, which deletes that log. Should the log also be copied off the box?
- **Decision:** Yes. The log goes to the operator's archive next to the database archive, on top of the on-box count, and is held under the database archive's custody and end date: held until the release and deleted afterwards. The line count of the copy has to match the on-box total. Because `future/0325` says nothing is copied off the box, that item and the release-readiness PRD's archive row are amended to name the log.
- **Why:** The operator took the arbiter's recommendation to do both.
- **Supersedes:** none

### rr-w2b-plan-4 — the refund test runs that night only on a clean result

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** For the refund test, the development build goes back onto the iPad over the TestFlight build: a second app swap on the live test root (the root key of the iPad test mesh), and stops the beta entitlement host while it runs. Run it that night, or wait?
- **Decision:** That night, only if two things both hold: the TestFlight build showed the same root fingerprint and epoch, and the build's purchase bind (the subscription's binding, signed with the root) was accepted. The same read-before-and-after and no-write rules apply as for the first swap, and the app is never deleted just to get an install through: if Xcode refuses to install on top of it, the test stops there. Otherwise the refund test waits for another sitting.
- **Why:** The operator picked the recommended option, after a note from a second session pointed out that the first swap's question had not mentioned this second one.
- **Supersedes:** none

### rr-w2b-plan-3 — the voucher test may remove and re-add the test root's row

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** To prove which entitlement row mints the test seats' relay vouchers, may the test root's complimentary entitlement row be removed for the voucher request and re-added straight after?
- **Decision:** Yes, each line on the operator's words in the session that runs it, under three conditions: the row is removed only after the list shows the purchase row active; the row is captured first so the re-add is identical; and the list is read again afterwards.
- **Why:** The operator picked the recommended option: it discriminates, and a forgotten re-add fails loudly, since the test seats lose admission when the sandbox purchase lapses.
- **Supersedes:** none

### rr-beta2-sync-6-3 — merge commits are checked by hand

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The clerk's commit-verify script failed the main-into-beta sync merge on two lines. Does the merge stand, and what happens next time?
- **Decision:** The merge stands, verified by the arbiter by hand; the two failures came from the script's single-parent check applied to a two-parent merge. From now on, merge commits are not sent to that script; the arbiter checks them by hand. A changed script comes back to the arbiter to be read before use.
- **Why:** The script was built for single-parent commits, so on a merge its failures say nothing about the merge.
- **Supersedes:** none

### rr-wave-rules-2 — the operator confirms the week's caveats

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-wave-rules-1, the arbiter put the week's process rules in force with narrowing caveats, for the operator to confirm. Are the caveats confirmed?
- **Decision:** Confirmed as written. The caveats, in short: the clerk may run only scripts whose hashes the arbiter has cleared, and a clerk pass never stands in for the arbiter's clear; a reviewer's non-blocking notes fold in verbatim only where the reviewer supplied the words; small consistency edits apply to plan text before its approval, never to approved or normative text; and a second checker may confirm a re-clear only when every changed line is a token, with anything that gates a launch kept with the arbiter.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-advisor-rule-1 — which sessions carry an advisor

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The week's rules gave Opus sessions a Fable advisor more widely. Which sessions keep one?
- **Decision:** The operator set it session by session. The week's rules restate it as: an Opus session carries a Fable advisor only for security work or a security design, and a Sonnet session may carry an Opus advisor; a Fable session carries none.
- **Why:** The operator answered each session's question as it was posed.
- **Supersedes:** rr-wave-rules-1 (in part: who carries an advisor); rr-sunday-models-1 (in part: one lane's advisor)

### rr-wave-rules-1 — the week's process rules, in force with narrowing caveats

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** partly superseded by rr-advisor-rule-1
- **Question:** While the operator was away, the coordinator proposed the week's session roles, an advisor rule and four standing process rules (how a reviewer's notes fold into a plan before its approval; when small consistency edits are allowed; when a second checker may confirm a launch-sheet edit or a re-clear), to be in force unless the arbiter found major issues. Are they?
- **Decision:** In force with caveats, each of which narrows a rule and none widens one, confirmed with the operator on return (rr-wave-rules-2). The arbiter first ran the second checker's scripts against wrong inputs and found one defect, fixed before clearing.
- **Why:** The operator's relayed instruction was to proceed unless the arbiter found major issues; the caveats close the gaps found.
- **Supersedes:** none

### rr-beta4-head-1 — the tester disk image is built after the sync

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** At which head is the macOS tester disk image built?
- **Decision:** At the beta branch's head, once the main-into-beta sync has merged. At the release-readiness close, a check confirms that nothing the image builds from changed before the beta cut; if anything did, it is rebuilt.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-astra-review-2 — an independent review of the coordinator-roles plans

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Does rr-astra-review-1's independent review extend to the coordinator-roles design (where a mesh's coordinator runs, and what a member with no capability key may do)?
- **Decision:** Yes, for its first two plans: part 1 (the rule for members with no capability key) and part 2 (the coordinator running by default), before either reaches the operator for approval. The design session writes each brief; part 3, a survey, needs none.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-astra-fix-author-1 — a blocking reviewer writes the plan fixes; another model reads them

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Both independent reviews came back blocking, on the phone-side compose plan for members with no capability key and on the join plans. Who writes the plan fixes?
- **Decision:** The independent reviewer, under a write-enabled brief the arbiter clears: it edits only that track's PRD in the plan's worktree, commits, builds and tests nothing, maps each finding to its fix, and writes any ruled item or choice as a proposal with the ruled text kept. A reader of another model family checks the edits and commits them.
- **Why:** The operator picked the recommended option: the reviewer already holds the context, while fixes from a different model take longer to reach a clear verdict.
- **Supersedes:** none

### rr-astra-review-1 — independent review at two points on the join and compose designs

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** Given how much rests on them, should the join and compose designs get an independent review from a model outside this project's usual family, and at what points?
- **Decision:** At two points per design. First, on every plan that comes back to the operator by name, before approval: a read-only review whose first line says block or clear, delivered with the plan. Second, at code-complete on every PR that touches a trust boundary, with its merge held until the review clears.
- **Why:** The operator raised the question and accepted the arbiter's proposal of these two points.
- **Supersedes:** none

### rr-splice-guarded-1 — throwaway weakenings of a guarded file in test-proof runs

- **Date:** 2026-11-13
- **Decided by:** operator
- **Status:** in force
- **Question:** A test-proof tool shows a test discriminates by weakening the code under test and watching the test fail. Under rr-compose-q3-1 every edit to a guarded root-app file comes to the operator by name. Is a throwaway weakening such an edit?
- **Decision:** No: it is allowed as a class, for throwaway weakenings only, and any kickoff that relies on it must carry five conditions. The patch is kept as a file with the run's record; it is never staged or committed; before any other work it is undone, leaving `git status` clean and `ios/tools/assert-bounded-egress.sh` passing; it runs only in a simulator, with no device build or install; and nothing built from it is archived. Any real change to a guarded file or to the guard script still needs the operator's approval by name.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-endpoint-design-1 — the phone-endpoint design lands as its own docs PR

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone-endpoint design (a phone app exposing an inference endpoint) has a PRD and earlier rulings but no PR. When and how does it land, given the join design's open shapes?
- **Decision:** As its own docs PR, before its first spike session and only after W3's window. It brings the design's earlier rulings into the ledger, marks its PRD as not greenlit, and marks open, pending the join plan, the two statements that conflict with the join design's shapes. It does not greenlight the PRD.
- **Why:** The operator took the arbiter's recommendation.
- **Supersedes:** none

### rr-addr-check-4 — public-infrastructure addresses are scrubbed at the public flip

- **Date:** 2026-11-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Committed files carry public-infrastructure addresses and the seats' private host-name domain. Scrub them now?
- **Decision:** No: each PR scrubs only its own lines. The existing values are collected into one owed item, t13/86, gated on the repository going public (the release-readiness PRD's REL-2) and limited to what REL-2 does not already name; history is not rewritten (REL-10). The arbiter's reading of the operator's agreement, which the operator did not correct: fleet names are public, and the private domain suffix stays out of new text.
- **Why:** The operator agreed with the arbiter's recommendation.
- **Supersedes:** none

### rr-ci-bun-integrity-1 — bun's install in CI has no integrity check

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The release and CI workflows install bun through a pinned setup action that downloads, unzips and compares the reported revision, checking neither a checksum nor a signature (per the release-readiness review session's read). What follows?
- **Decision:** An owed item in the release-engineering track (t9/36): a checksum for each platform, stored next to `.bun-version` and verified both in CI and by the local disk-image script, proved to fire on a wrong hash. Its Blocking line is the arbiter's default: it does not block Gate BETA; the operator may set it, and the public-release answer is left to the operator. The local tester disk image, whose bun download was checksum-verified, is at parity with CI or better, so nothing is added to owed t13/99.
- **Why:** As the coordinator's filing put it, every signed release artifact otherwise trusts the download host for its bundler.
- **Supersedes:** none

### rr-join-q2-gate-2 — the relay builder's slot fence is a small addition

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Under rr-join-q2-gate-1, the install-gate change stops and is reported to the coordinator if it proves more than a small addition. The relay builder reported a fence per slot: pruning holds that slot's install lock while it observes and detaches, and the gate, holding the same lock, checks registration again and reads the root's floor; it came with three unit tests and a green gate. Is that a small addition?
- **Decision:** Yes, on three conditions: its commit message gives the order in which the three paths take their locks and explains why none can take them the other way round; the brief for the PR's review lists this change separately; and the close reports, test by test, whether each was proved to discriminate.
- **Why:** It was judged on the builder's reported figures; the arbiter did not read the diff, which the PR's review round reads. It is small in lines but not in kind, since it adds a second lock inside pruning on the relay's admission path, hence the conditions.
- **Supersedes:** none

### rr-fragment-mayedit-1 — three builder PRs carry their own ledger fragments

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Several builders' PRs implement rulings of their own, and rulings.md rule 6 says an entry rides the PR that carries its change. May those PRs add a fragment, when their kickoffs did not list one?
- **Decision:** Yes: the first join build, the phone-side compose build and the release-readiness review session may each add a single fragment of their own in `docs/decisions/pending/`, holding the rulings their commits name. The arbiter sweeps every row.
- **Why:** rulings.md rule 6: an entry rides the PR that carries the ruling's change.
- **Supersedes:** none

### rr-owed-overflow-1 — owed items file by subject once t13 is full

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** partly superseded by rr-owed-partition-1
- **Question:** The tracker allows two-digit owed numbers only, and release-readiness t13 has reached 99. Where does a new release-readiness owed item go?
- **Decision:** By subject, in the open owed directory of the track that owns it; the directory chosen must stay open through the item's Blocking horizon. Three-digit owed numbers are themselves owed, as t11/11.
- **Why:** The tracker refuses a hundredth item in a directory (`tools/tracker/README.md`).
- **Supersedes:** none

### rr-r6-w3-gaps-1 — W3's gaps: five runbook gaps, and one behaviour owed

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** W3 found six gaps in the re-root runbook. Which need an owed item?
- **Decision:** The sixth, a seat whose clock runs ahead stepping its relay voucher's expiry back at each refresh (unverified in code), is owed as t8/08, with its Blocking line the operator's to set after a trace of the refresh scheduling. The first five need no owed item if the runbook text fixing them lands before the beta cut; the release-readiness review cites the landed lines for each, and files any that have not landed.
- **Why:** Left unfiled, the gaps would be lost when the release-readiness review session ends.
- **Supersedes:** none

### rr-dmg-bun-1 — the tester disk image builds with the pinned bun

- **Date:** 2026-11-15
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The macOS disk-image build script installs dependencies with `bun install` and never checks the bun version, and only CI reads the repository's bun pin. The build machine had a newer bun. Which bun builds the tester disk image?
- **Decision:** The pinned version (`.bun-version`), installed beside the newer one, with the release checksum verified, `bun --version` shown from the build's own path, and `bun.lock` shown unchanged after the build. The script's own gap is owed as t13/99.
- **Why:** An off-pin build fails silently, producing a bundle no CI lane built; a pinned build fails visibly.
- **Supersedes:** none
