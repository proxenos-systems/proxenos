# Release-engineering follow-ups (pre-1.0)

These are deliberate compromises taken during 0.0.x to keep dev ergonomics
smooth. They are **not** "minor issues" in the `docs/future/` sense — each is a
known blocker that must be revisited **before a tagged release**. `CLAUDE.md`
links here rather than carrying the detail inline.

> **The correctness gate on going public has LIFTED (2026-08-19, `0.24.1`).**
> [`docs/prds/repo-correctness-hardening.md`](prds/repo-correctness-hardening.md)
> is closed: all 40 audited findings plus six the re-verification sweep added
> are fixed or explicitly deferred with reasoning. That mattered here because
> the AGPL relicense makes the tree readable by anyone, at which moment a
> fail-open filesystem boundary in a shipped sandbox stops being a bug and
> becomes a working roadmap against every deployed instance. It was the
> critical finding, and it is fixed. **One item remains open by decision,
> recorded in that PRD's close section: N6 (a registered audit kind with no
> producer, a governance question). R23's durable half, the other item the
> close deferred, closed with #796. N6 is not a publish blocker; it is named in
> the security posture statement,
> [`docs/security-posture.md`](security-posture.md)**, since a reader of the
> public tree can find it from this file.

- **Memory backend gating**: `proxenos-daemon` currently links
  `proxenos-credentials` with `test-memory-backend` enabled, which means
  `--backend memory` is always usable in the daemon binary. Pre-1.0, we accept
  this for test-spawning convenience. Before release, split into a daemon-level
  `test-memory-backend` feature that flows through to proxenos-credentials, drop
  the unconditional `features = ["test-memory-backend"]` on the dep, and have
  `--backend memory` error out at runtime in release builds. See TODO comments in
  `crates/proxenos-daemon/Cargo.toml` and `crates/proxenos-daemon/src/main.rs` for
  the concrete steps.
- **macOS code-sign detection** — **RESOLVED (v1.0/8.6).** The Phase-3.8
  unconditional "dev build keychain prompts may appear" advisory is now gated on
  a real `codesign --verify -R="anchor apple generic"` self-probe
  (`crates/proxenos-daemon/src/main.rs::is_release_signed`): a Developer
  ID-signed build (stable Apple-anchored designated requirement) stays quiet;
  only an unsigned/ad-hoc build gets the advisory. Shells out rather than
  linking `Security.framework` `SecCode*` because the daemon forbids `unsafe`.
- **Launch-at-login: revisit `launchctl` → SMAppService (decided at v1.0/8.6).**
  8.6 registers the bundled `proxd` LaunchAgent via `launchctl`
  (`app/src-tauri/src/launchd.rs`) — chosen because `SMAppService` needs `objc2`
  `unsafe` (outside the no-`unsafe` allow-list, which lists only
  ipc/sandbox/agent-entrypoint) and a Developer-ID signature to register, while
  `launchctl` is plain-safe Rust and works under the ad-hoc dev DMG. Before
  release, revisit migrating to **`SMAppService`** (`objc2-service-management`):
  it surfaces the agent in **System Settings ▸ Login Items** (user-visible /
  approvable) and uses a bundle-relative `BundleProgram` that survives the app
  being moved (the `launchctl` plist hardcodes an absolute `proxd` path,
  re-written on launch as the mitigation). The cost is the deliberate one:
  **expand the `unsafe` allow-list to include `app/src-tauri`** (README +
  `invariants.md` + per-block `// SAFETY:` comments) for ~3–4 benign `objc2`
  calls (`agentService` / `register` / `unregister` / `status`). Now that
  Developer ID signing is the release default, the can't-register-under-ad-hoc
  objection no longer applies. Decision: weigh the Login Items integration +
  relocation-survival against the allow-list expansion; if yes, swap the
  `launchd.rs` internals — the command surface (`launch_agent_status` /
  `launch_agent_set`) and the Settings toggle stay unchanged.
- **`cargo-semver-checks` baseline**: the plan called for adding this as
  regression defense for the `Secret` type's no-Display/Serialize/PartialEq
  invariants. Pre-1.0 we deferred the install + CI-lane work — the four
  `compile_fail` doctests on `Secret` are doing the load-bearing work and they fire
  on every `cargo test` run, which is sufficient for now. Before release, install
  `cargo install cargo-semver-checks`, capture a baseline against the Phase 3 close
  commit, and add a CI lane on PRs touching `proxenos-credentials`. The
  compile_fail doctests stay as the primary defense; semver-checks is the
  belt-and-suspenders. **As built (release-readiness T9b, 2026-10-12):** an
  advisory `.github/workflows/semver.yml` (not in ci-gate, not required: pre-1.0
  a patch may break the API) runs cargo-semver-checks 0.51.0 on PRs touching
  the crate or the workspace crates in its signatures. Its baseline is the PR's
  MERGE BASE, not the Phase 3 close: a fixed old baseline reports every break
  since then on every PR, so it cannot say which PR made one. Measured locally
  on toolchain 1.98.0: the unchanged crate passes 202 checks; dropping the
  `ResolveConsumer` re-export fails `enum_missing` (exit 100). It cannot see
  `Secret`'s invariants at all: an ADDED `Display` impl is a minor,
  non-breaking change to it, so the doctests and `assert_not_impl_any` guards
  remain the only defense there. Making it a gate is the operator's call.
- **Rootless-by-default operationalization (ADR 0008)**: 4.9 made the native-Linux
  backend run rootless and ADR 0008 made rootless the default posture (root = the
  auto-detected fallback). The runtime already does the right thing — auto-detect
  on `host_uid`, and the entrypoint fail-closes when landlock can't engage on a
  writable rootfs. Deferred to pre-release: (1) daemon-startup + `proxenos-doctor`
  **mode/guarantee reporting** and the per-scenario warn/ack/fallback behaviour for
  degraded hosts (rootless on kernel 5.19–6.1 → surface the rootfs-RO truncate
  residual; no landlock or no `systemd --user` → fall back to root or require an
  explicit operator acknowledgement, never a silent unconfined run); (2) a
  **privilege audit** confirming nothing in the shipped shape needs root beyond the
  optional mount-RO layer; (3) **root-mode coverage** on a privileged CI lane
  (root's absolute cgroupfs path + `MS_RDONLY` rootfs are currently only exercised
  by the same `native_linux` suite run rootless on the devbox); (4) the
  **packaging / systemd-unit** change that runs `proxd` as a non-root user by
  default, plus deployment docs for the root fallback; and (5) the
  **hosted-CI in-container PTY substrate gap** — the live PTY attach twin
  (`live_linux_pty_attach_interactive_session`) fails on hosted `ubuntu-latest`
  rootless (the create succeeds but the in-guest ptmx/slave setup dies on that
  kernel's rootless devpts/landlock substrate) and is opt-in-gated behind
  `PROXENOS_LIVE_PTY_TESTS` until a privileged/matching lane can reproduce and
  fix it; detail in `docs/future/0052-rootless-hosted-ci-pty-substrate.md`. See
  `docs/decisions/0008-rootless-by-default.md`.
  **Status (release-readiness T7d, 2026-10-15):** (1), (2) and (4) are closed:
  the startup posture line, `proxenos-doctor sandbox` and the typed `unavailable`
  refusals; the privilege audit and the root-mode docs in
  `docs/architecture/linux-packaging.md`. (3) **Accepted risk (operator,
  2026-10-15):** root mode has no privileged CI lane; root is descoped for this
  release, so the gap covers no supported mode; `future/0276`. (5) **Accepted
  risk (operator, 2026-10-15):** the hosted-CI in-container PTY substrate gap stays
  a documented limitation; `future/0052`.
  **Status (ADR 0039, 2026-12-27):** the Linux container tier is removed. The
  startup posture line and `proxenos-doctor sandbox` of (1) are gone with it, and
  (5) ends with `future/0052`; `proxenos-doctor virtualization` reports on the
  micro-VM.
- **Windows DPAPI / Credential-Manager custody (v1.0/phase-12, deferred from
  M12.5b)** — **credential-vault half DISCHARGED at byzantion/7.2** (2026-07-13):
  `keyring`'s `windows-native` feature is on, the Windows daemon boots
  doctor-enabled against the real Credential Manager (no `PROXENOS_SKIP_BACKEND_DOCTOR`),
  and per-user DPAPI custody is proven on Mjolnir (a daemon-enrolled secret reads
  back for its owner but returns `ERROR_NOT_FOUND` for a second local user AND
  SYSTEM). **The mesh-keyfile custody half DISCHARGED at byzantion/7.3**
  (owner-scoped DACL enforcement on `transport.key`/`capability.key`, the unix
  `0600` twin) — **`future/0036` is CLOSED IN FULL and this hard gate is
  cleared.** Detail + the session-type matrix:
  `docs/future/0036-windows-dpapi-credential-custody.md` and the
  byzantion/phase-7 PRD 7.2/7.3 closes.
- **Windows guest: fat-initramfs → VHDX rootdisk + host-visible workspace shares
  (v1.0/phase-12, production-hardening)**: the M12.6 fat flagship guest is a fat
  gzip-cpio **initramfs** (Node 24 + Bun grown onto the disk-less
  `LinuxKernelDirect` contract), chosen because an initramfs is a writable tmpfs
  root (the recipe's harness writes need no separate mount or host-share device)
  and reuses the proven M12.4 boot (no storage-device enumeration / no switch_root).
  The accepted cost is **per-UVM RAM** — the whole userland is resident,
  uncompressed, with no demand-paging or shared host page cache (a read-only VHDX
  would be demand-paged + host-cached across UVMs). Before the native-Windows tier
  is offered as a production posture, migrate to a **VHDX rootdisk** (a SCSI/
  VirtualDisk storage device in `proxenos-hcs::document`, the kernel storage config,
  the `rdinit=`→`root=… init=` switch_root pivot) + **host-visible workspace shares**
  (a Plan9/virtio-fs host-share device for `Mount::Bind`). Trigger: production fleet
  density / a read-only-root posture requirement. Detail + steps:
  `docs/future/0037-windows-guest-vhdx-rootdisk-host-shares.md`.
- **Windows binaries ship unsigned (no Authenticode) through initial
  testing**, so Windows names their publisher "Unknown publisher". Observed at
  gortyn/8.0 (2026-10-13, mjolnir, on the operator's login after the G4b
  hibernate resume): a Windows Defender Firewall prompt asked to allow the
  seat's `proxd.exe` (`C:\users\dustin\proxenos-seat\bin\proxd.exe`) on
  private and public networks under "Unknown publisher"; the operator
  cancelled it, and the firewall rules were verified unchanged (the seat's
  Private inbound UDP allow plus the Public inbound TCP and UDP blocks) with
  the mesh unaffected
  (`docs/prds/gortyn/results/transcripts/M8.0-mjolnir.txt` §G4b).
  One exception since 2026-12-23: no Windows build is published with an
  unsigned helper in it, a beta included (rr-posture-rows-13), so the helper's
  signing comes before the first published Windows build that contains it. For
  the other programs, Authenticode signing is planned before the public release
  (t9/05's gate), not during initial testing: Microsoft's code-signing
  certificate is more involved and more expensive to obtain. The existing scope
  note in
  `docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md` §Non-goals (L77–80:
  the Tauri Windows app, "Authenticode/EV signing + MSIX/WiX packaging")
  covers the app, not the daemon binary; this item is the daemon's and the
  helper's.
- **Licensing & legal go-public items (ADR 0009)**: the relicense to AGPL-3.0-only
  (`docs/decisions/0009-agpl-open-core-and-cla.md`) shipped the CLA,
  commercial-license, and security docs as *scaffolds* (drafts, `<PLACEHOLDER>`
  tokens, a wired-but-unarmed CLA bot). Before the repository goes **public** /
  before a tagged release: (1) **CLA texts final; armed at the flip** —
  `CLA-individual.md` and `CLA-entity.md` are the Harmony Contributor Assignment
  Agreements (HA-CAA-I and HA-CAA-E, v1.0) with Section 2.3 Option Five, their
  placeholders filled. The hosted **CLA Assistant** GitHub App (cla-assistant.io,
  operated by SAP) enforces it, armed at the flip; SAP's hosted service holds the
  signer records (each signer's GitHub account, the fields its form asks for, the
  signing time and the agreement version signed). The operator's steps, each an
  outside-platform act with its own go: install the app on the public repository
  only; put the individual agreement, byte-identical to the merged file, in a Gist
  owned by a dedicated PBC-controlled GitHub account (a Gist belongs to a user
  account),
  with a `metadata` file whose form asks for agreement (required), full legal name
  (required), email (prefilled from GitHub) and whether the signer signs for
  themselves or for their employer (required), and link the repository to it at
  cla-assistant.io; allow the bot accounts that open pull requests here
  (`dependabot[bot]` today) in the app's dashboard, before the check is
  required; require the `license/cla` check on `main` (it would join
  `ci-gate`, which classic protection and the queue's ruleset both require; it
  is required only after it is shown to report on merge-queue refs; if it does
  not report there, it cannot be required, and how the CLA is enforced is then
  the operator's decision before outside pull requests are accepted); export the
  signer list
  as CSV monthly, at each agreement-text change and before each tagged release,
  into `corporate-records/ip/`, each export beside a note of the agreement version
  signed (the commit hash of the CLA files and the Gist revision). An employer's
  entity agreement is signed out of band (a signed copy emailed to
  legal@proxenos.systems) and filed in `corporate-records/ip/`, noted with the
  GitHub accounts it covers, before that person's PR merges, as are the other
  executed instruments (employee/contractor
  IP assignments). Arming does not open outside pull requests, which are not
  accepted yet.
  (2) **Entity / IP assignment — RESOLVED at `0.16.1` (2026-07-09)**: the PBC is
  **formed** (**Proxenos Systems PBC**, a Delaware public benefit corporation) and
  the founder→PBC IP assignment is **executed** — not via the standalone
  **Technology Assignment Agreement (TAA)** this item anticipated, but via **§2
  ("Purchase; Assignment of IP and Other Assets") of the founder's Restricted
  Stock Purchase Agreement, executed 2026-06-22**: the founder's entire right,
  title and interest in the Technology, all Derivatives, all Intellectual
  Property Rights and Embodiments, with Exhibit C (Excluded IP) = "None" (the
  HA-CAA's Section 6.3 makes any assignment of the rights received through it
  conditional on the assignee agreeing in writing to abide by it). Clean title
  established, the `0.16.1` sweep flipped every
  `// Copyright … Dustin Douglas` header workspace-wide to **Proxenos Systems
  PBC**, updated `NOTICE` / copyright-holder references, and armed a CI holder
  check — the `license` job now enforces the holder line beside the SPDX tag.
  (3) **Commercial-license terms** — the `ee/` grant is v1.1 since 2026-12-15:
  view and study only; any other use needs a written agreement. Legal review of
  `COMMERCIAL-LICENSE.md` and `ee/COMMERCIAL-LICENSE.md` follows the source
  release (rr-legal-review-timing-1) (the contact was filled with
  dustin@proxenos.systems at `0.16.1`); nothing sells until the
  CLA is in force. (4) **SECURITY.md activation** — the contact was filled with
  security@proxenos.systems on 2026-10-28 (the address the company
  website's security.txt publishes); enable GitHub private vulnerability
  reporting. (5) **Domains and a usage policy** —
  reserve domains + variants, and publish a **trademark usage policy** (what forks,
  packagers and derivative builds may call themselves and how they may use the mark)
  (rr-w1-3, 2026-11-05). (6) **Dependency-license clean pass** — `cargo deny check
  licenses` green; resolve any flagged dependency before tagging. (7) **Placeholder
  + stale-reference sweep** — all `<PLACEHOLDER>` tokens filled; no stale FSL refs
  (except ADR 0009's Context).
  (9) **Provenance timestamps (added 2026-09-30)** — anchor an independent
  timestamp on each release tag's commit, and periodically on `main` before the
  public flip: OpenTimestamps (stamp the commit hash) or an RFC 3161 timestamp
  authority. Store the proofs in `corporate-records/`, not this repo. At the
  public flip, request a Software Heritage archive of the repository. Why:
  commit signatures prove authorship, not time — the dates inside a commit are
  signer-asserted — and one anchored commit vouches for every commit before it
  through the hash chain.
  See `docs/architecture/licensing-and-contribution.md`.
- **Claude Code PR review — on demand, maintainer-only (rewritten
  2026-10-07)**: `.github/workflows/claude-code-review.yml` runs ONLY when
  someone with write access comments `/review [delta] [effort] [model]` on a PR
  (`/review help` prints usage); nothing runs on a push. It runs Claude
  Code's built-in `/code-review` skill on the PR head the request resolved
  to, authenticated by the `CLAUDE_CODE_OAUTH_TOKEN` subscription token (a
  repository secret, which a workflow run from any branch here can read; the
  probe lane uses the same one, and the workflow's header says what keeps it
  from a fork's change), and
  leaves inline findings plus ONE status comment per request naming the
  commit, model and effort — that comment, not a check colour, is the record
  that a head was reviewed. Every review reads a pinned diff, `git diff
  <base>..<sha>` in its own checkout (a whole-PR review's base is the merge
  base GitHub computes for the PR), never the PR's live diff. The skill
  posts inline only when IT judges the target a PR, and a pinned range is
  not one to it (8 of 22 runs posted with the system prompt naming the PR,
  2026-10-08/09), so the session posts nothing. The skill's review agent ends
  in its findings as a JSON array; the CLI at this pin rewrites the array as a
  numbered list in the final message, and `--forward-subagent-text` keeps the
  agent's own messages in the session's record. The Report step
  (`tools/review/report.py`, fetched from the default branch, never run from
  the PR's checkout — the step holds the job token) takes the findings from
  that agent's last message only, never from the numbered list, and posts
  every finding
  anchored inside the pinned diff as ONE review pinned to the reviewed sha,
  sanitized as the action's inline tool would, each ending in a hidden
  `<!-- claude-review finding=<run>/<n> -->` marker; findings it cannot
  anchor are listed in the status comment, whose header counts both (it gives
  no inline count when none of the findings has a thread, or when more than 32
  were reported). No
  session- or PR-derived text in a comment BODY it posts (a finding's
  `file`, the model id, an unread changed file's NAME) can contain `<!--`
  (comments stripped to a fixed point, a surviving opener escaped), so
  neither the session nor a file name can forge the `reviewed=` marker a
  `delta` starts from; until #608 the unread names went out raw, so a name
  holding the marker could. An inline comment's `path` field is exempt: it
  must stay the raw diff path for GitHub to anchor it, and it is never a
  marker source, since every marker reader (the `delta` lookup,
  `tools/review/threads.sh`, `yield.sh`) takes markers only from comment
  bodies, and a path that anchors is a key of the pinned diff, where git
  C-quotes any control character. A
  review is green only when that list could be read (an explicit `[]` is "no
  findings"; no list, a damaged entry, another code fence beside the list or
  more than one review agent is red)
  and its coverage is CERTIFIED from the session's own
  transcript: the Report step lists the changed files itself and credits
  each one through one of two channels. The first: a step before the
  session writes the pinned diff to `./.review-diffs/` in the checkout, one
  file per changed path in parts of at most 20 KB (the Read tool returns a
  bigger file cut short at its token cap), with the default branch's
  `report.py --write-diffs`, after removing whatever the PR committed at that
  path; the request names the directory, since the skill's forked review
  agent sees the request but not the appended system prompt (a 2026-10-12
  replay); and a file counts when the session's Reads of its parts returned
  every line `report.py` recomputes. The second: each one's `diff --git`
  header in the output of a diff command the session ran (a chained command
  only when every segment is a diff, a header-free listing or a bare `echo`
  — `git diff … && cat planted.patch` credits nothing since the per-file
  diffs landed; nothing counts from a `cd`/`pushd`/`popd` that ran (a
  refused one never did) until a call starts `cd <workspace> &&` (the agents'
  habit, which puts the shell back in the checkout), nor a `git -C`,
  because a PR can commit a bare repository whose diff prints any header,
  nor a `gh pr diff` of anything but this PR by number, since any fork can
  open a PR whose diff it chose) or its Read of the exact file the CLI
  saved that output to — a header in any other file does not count, since
  a PR can carry fake ones. The PR's `.gitattributes` cannot hide a file's
  content: its `-diff` makes a plain diff print the header and `Binary
  files … differ`, so the writer diffs with an empty attribute source and
  that stanza counts only for a file that is binary without it. A path
  whose name is not valid UTF-8 never certifies (the run says which): two
  such names can decode to the same text, and one file's diff would credit
  both. Anything less
  is red and names the files never read. The default model is `claude-opus-5-6`, pinned
  rather than the `opus` alias: the alias resolves on the CLI the action pin
  bundles, so a pin bump would move it silently. The repo variable
  `CLAUDE_REVIEW_MODEL` moves the default without a PR; per request, any
  alias or `claude-…` ID runs the whole review, subagents included.
  **`/review delta`** reviews only the commits since the PR's last completed
  review — a fix round — so settled findings on unchanged lines are not
  raised again; with no completed review yet it reviews the whole PR and the
  status comment says so; `/review <sha>..` takes an explicit base. The base must be an
  ancestor of the head and a commit of the PR (a rebase or force-push is
  refused with a pointer to a whole-PR review); `delta` reads it from the
  `<!-- claude-review reviewed=<sha> -->` marker the Report step writes on a
  successful whole-PR or `delta` review, never on an explicit-base one, whose
  base may never have been reviewed.
  **Go-public posture, already in place**: the action is SHA-pinned
  (`v1.0.298`, past the GHSA-8q5r `.mcp.json` fix); `show_full_output`
  follows `github.event.repository.private`, so transcripts stop reaching the
  world-readable logs at the flip with no edit — for NEW runs only. **Before
  the flip, once:** the first `/review` after the v1.0.298 bump is read for
  `permissionMode` in its init event (in the run log only while the
  repository is private); anything but `default` stops further reviews until
  it is fixed. From the first review on, `report.py` also holds the line: it
  withholds a review unless every init message in its record says `default`,
  which catches a wrong mode after the session ran, not before. **A flip
  step, not automatic:** every review run since July (the automatic era, and
  `/review` while private) wrote its full transcript — files read, command
  output — into its Actions log, and making the repository public is expected
  to expose existing run history and logs (confirm against the warning in
  GitHub's change-visibility dialog). That exposure is every workflow's
  retained run history (90 days), not only the review's, and the ordinary CI
  logs come from the project's own runners. Before the flip, back the runs up
  to a private repository, then delete every workflow run, with its logs and
  artifacts — `gh run list --all --limit <n>` (its default is 20) then `gh
  run delete <id>` per run, and check that no artifact is left — in the same
  window as the scrub commit above, so nothing it scrubs survives in a log.
  Comments post through the job
  token (contents read, PR + issue write — the prompt-injection ceiling);
  Claude gets file tools scoped to the workspace, `gh pr diff`/`gh pr view`
  as its only granted commands, hooks disabled, the OAuth token scrubbed from
  subprocess environments (bubblewrap, installed by the workflow), and
  `.git/` plus the git commands that print the token-bearing remote URL
  denied. The job token itself stays reachable — `gh` needs it in its
  environment, so `gh pr view --jq '$ENV.GH_TOKEN'` prints it — which is why
  its scope is the ceiling, not its secrecy. No `Skill` tool: a project
  skill's `allowed-tools` would pre-approve tools for the whole session. A
  fork's PR gets no review: the parse job refuses it with a reply, before the
  review job checks anything out or is given the token, and the pinned action
  would skip it too (`allow_fork_prs` left unset). No fork's PR has tested
  this yet. A maintainer carries a fork's change onto a
  branch here. A `/review` still runs on a same-repository PR's head with
  secrets present, which is sound only while nothing in the job can EXECUTE
  a file the PR supplies, WRITE a file, or READ outside the workspace. The
  rules that keep it so (the reasons are on the allow-list in the
  workflow): never add a
  build, test or package-manager command; never add a `Bash(git …:*)` rule —
  it admits `--output=<path>` (a file write with PR-controlled content, and a
  write to `$GITHUB_ENV` is code execution in later steps) and `blame
  --contents` (an arbitrary read), which the CLI's own vetting refuses when
  no rule overrides it; never unscope Read/Grep/Glob — unscoped, they read
  `/proc/self/environ`, the OAuth token included; and never let the PR's
  instruction files reach the session. These rules stay with forks skipped:
  a same-repository branch is no more trusted than a fork's, and the refusal is
  one check in the parse job and one action input. The action restores only its ROOT
  config paths (`.claude`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` since
  v1.0.298, `.mcp.json` and a few more), but Claude Code also loads nested
  `CLAUDE.md`, `CLAUDE.local.md` and `.claude/` as memory, a nested
  `AGENTS.md` is an instruction file, the built-in `/code-review` follows the
  root `REVIEW.md`, and an instruction file's `@path` imports load at startup,
  outside the Read scope and past the `.git/` deny — `@.git/config` (the
  remote URL carries the job token) or `@/proc/self/environ` (the OAuth
  token), with a request to echo it into the posted final message. Whether
  headless mode follows an import from outside the project is unverified;
  the fix does not depend on it. A step before the session deletes every
  `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md`, `REVIEW.md` and `.claude` the
  PR supplies at any depth (outside `.git/`, never following a link) and puts
  back the default branch's root `AGENTS.md` (which the action at v1.0.298
  restores too; the step's own copy keeps it main's whatever a later pin's
  list holds), from a
  fetch of its tip into a throwaway repository (the checkout's `.git/` is
  never written), and only as a regular file: a symlink, a tree or a
  gitlink there fails the step. The root `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and `.claude/` the session
  loads are the action's: after the step, it deletes each of its paths and
  checks it out from the default branch (agent mode's base on an
  `issue_comment`) whether or not it exists (restore-config.ts, config-branch.ts,
  run.ts and modes/agent at the pin), and the probe's P5 is a tripwire on a person's
  read of that code: it fails when any of the four files differs at the
  pin, by sha256, and proves nothing about what the restore does. The step runs before the action,
  whose `.claude-pr/` snapshot of its root paths would otherwise hold the
  PR's `CLAUDE.md` as a nested file. The review still reads the PR's versions
  from the pinned diff, which comes from commits, not the working tree. The
  pin step is the control. Behind it, a backstop: the Report step withholds
  a review whose final message, or whose review agent's last message, holds
  the OAuth token (passed to report.py
  only, for the comparison) or the job token as any 24 of its letters and
  digits in a row, or a `gh[opsur]_…`, `github_pat_…` or `sk-ant-…` shape
  with a body after the prefix — no findings posted, a "withheld" status,
  the step red. A token chunked shorter than that or encoded passes it.
  Its cost: a review that quotes a fixture token from the diff (this
  repository's credential tests carry `sk-ant-api03-…` ones) is withheld
  too; one that only names a prefix is not, unless a glob makes it read as
  a shape once markdown is stripped: the check strips every `*`, `` ` ``
  and `~`, every link destination, reference label, definition line and
  bracket (adjacent links show as one run), decodes named entities and
  drops invisible format characters (Unicode Cf, U+034F and the variation
  selectors), then reads that text as is, and again with the link syntax
  kept (an undefined label or a stray `](…)` is shown), each with every
  `_` removed (`sk-_ant_-…`) and with each `_` run collapsed (`_ghp_\_…`
  shows `ghp_…`). It strips rather than pairs, because pairing by hand let
  `**s*k***-ant-…`, which GitHub shows whole, through.
  `` `sk-ant-oat*`-prefixed `` is therefore withheld, a false withhold
  accepted (operator, 2026-10-28). Three known gaps, recorded by the
  maintainer's ruling on #770 (2026-10-28); each regex fix tried in that
  round regressed other inputs, so the check is frozen at d2e1bcb8 and each
  gap is pinned by a test that asserts the posted behaviour by name
  (`test_known_residual_…`):
  (1) a real link inside a span that is not a link
  (`[x](a b [sk-ant-oat](c)[01-cutcutcut](c))`, or the same inside
  `][…]`) is posted, though GitHub shows the inner links' text as one run;
  (2) a destination with parentheses nested two or more deep
  (`[sk-ant-oat](a(b(c)))[01-cutcutcut](a)`) is not stripped, so adjacent
  links that GitHub joins are posted; (3) an image's `!` survives the
  stripped view, so a shape split by an image (`sk-ant-oat01![](a)-cut…`)
  is posted, though a known token split that way is still caught by the
  24-character window.
  **What the output check is, and is not** (operator, 2026-10-29): a
  backstop for accidental leaks — a credential posted verbatim or naively
  split, and the OAuth and job tokens as any 24 of their letters and digits
  in a row. It does not stop deliberate exfiltration: a session holding a
  token can base64 it, spell it out or spread it over several comments, and
  no output filter, however faithfully it models the page, catches that.
  The boundary is access control: the `--allowedTools` list and its scoped
  Read/Grep/Glob; the `Read(./.git/**)` deny and the `git config`/`remote`/
  `ls-remote`/`var` denies; `persist-credentials: false`; the job's minimal
  permissions; hooks disabled; the instruction-file pin step; a Report step
  that runs only the default branch's `report.py`, deterministically; and
  `probe-permissions.py` on every action-pin bump. Findings 1–3 above and
  the `` `sk-ant-oat*` `` false withhold stay as accepted limits of the
  backstop. **A GitHub-renderer check was built and shelved** on 2026-10-29:
  it rendered every postable body through `POST /markdown` and read the
  visible text, with an element allow-list. Each pre-check round found a
  new display class it misread (titles, `<ruby>`/`<rp>`/`<rt>`,
  bidirectional reordering, `<details>` ordering), and even a perfect
  renderer cannot stop encoding, so it bought little against the threat it
  was for. It is kept, unpushed, on the local branch `ci/review-gfm-api` at
  `8fdaee12`. **Planned: split the review job in two.** A model job whose
  token is read-only (`contents: read`, `pull-requests: read`), and a
  deterministic posting job that alone holds `pull-requests: write` and
  runs `report.py` on the first job's uploaded record; then a token the
  model somehow obtains can post or change nothing. To verify first: how
  claude-code-action's `github_token` input and its credential handling
  (the origin-URL token, `gh` in the session) behave with a read-only
  token; what the session still needs (`gh pr diff`/`gh pr view` read
  only); how the record crosses jobs (an artifact, read as data); and how
  `probe-permissions.py` adapts to two jobs' permissions.
  Part of the guarantee is
  the CLI's own command vetting, which ships inside the CLI the action pin
  bundles: `tools/review/probe-permissions.py` asserts all of it against that
  exact CLI version (about a cent on Haiku), runs the workflow's own pin step
  on a planted fixture first, and ci.yml's `review-probe` lane
  runs it on every PR that touches the review workflow, `tools/review/`, or
  the `.claude/` settings and skills and `.mcp.json` the action restores into
  a review — so a pin bump cannot land unprobed. Against the allow-list #533
  shipped, it went red on a real file write. **What it replaced, and
  why**: the automatic `pull_request` review on the upstream `code-review`
  plugin went green without reviewing in four documented ways — the action's
  anti-tamper skip on any PR editing the workflow (#197, once a trigger fix
  rode its branch), the plugin's draft gate (#197 again, before that), async
  subagents outliving the session (#62, #210), and the plugin's
  "Claude has already commented" gate, which skipped every push after a PR's
  first review. Each is gone by construction: an `issue_comment` run always
  uses main's copy of the workflow (so the old "never edit this file in a PR
  you want reviewed" rule is retired — an edit simply takes effect once it is
  on main), the built-in skill has no eligibility gate, and
  `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` keeps every subagent in the
  foreground. The plugin is all-rights-reserved, so it could never have been
  vendored and fixed in this repository. **Billing**: Max-plan usage through
  the OAuth token, not API rates (confirmed 2026-06-17; Anthropic billing is
  in flux — revisit if it changes). The plugin cost ~$5.5 per run, flat, on
  every push; on demand, a review is spent only when asked for.
  **Diagnosing a failed review**: the status comment says "incomplete" (the
  session concluded but never read some files' diffs — it names them — or its
  findings list could not be read: the comment says why, and
  [what to do then](build/review-process.md#when-to-run-what) is in the review page),
  "did not complete", or "withheld" (the final message, or the review
  agent's last one, held the OAuth or
  job token or a credential shape, so nothing of it was posted: read the
  PR's instruction files at every depth and the run by hand before another
  `/review`, since this is what an injection that worked looks like, and a
  quoted fixture token is the benign case; or the session's record did not
  show permission mode `default`: check the workflow's last `claude_args`
  flag and the action pin), links the run, and carries the
  session's final message when there is one (never when withheld); the
  Claude step's log has any error. A `max` or
  Fable review gets a 90-minute job timeout: one ran past 45 (#536). While the repository is private the
  log also holds the full transcript (`show_full_output`). The full history of the
  automatic era is in `git log -- .github/workflows/claude-code-review.yml`.
  The process around a review — the local round before each push (except the
  kinds under "A lane's order" in the review page), replying on and closing its
  threads, the yield metrics — is
  [`docs/build/review-process.md`](build/review-process.md).
- **`ci.yml` `preflight` — KEPT through the merge queue (was THROWAWAY)**: the
  plan to delete it with the `push: main` trigger at go-public is withdrawn.
  `ci.yml` is queue-ready (`merge_group` trigger; `ci-gate` over every gate
  lane, required by classic protection beside `windows`/`linux`/`macos` and by
  the queue's ruleset); the queue itself is a repository
  ruleset, an operator-owned setting, and turning it off restores direct
  merges. `push: main` stays because it carried the bundle producers, whose
  push run `tools/release/verify-close.sh` judged (since 2026-10-14 the
  producers run on a `workflow_dispatch` on `main` instead, and the push run
  builds the optimized AppImage, uploads none, and saves main's caches).
  `preflight` stays so that push does not re-run the lanes: it skips them
  when a `merge_group` run's
  latest `ci-gate` passed for that exact commit, or, failing that (no queue,
  or the API cannot say), when the merge tree equals the PR head's; anything
  else runs. It also refuses a `[skip ci]`-style directive in anything about
  to land, since one would suppress that push run. Concurrency needed no
  change: queue refs are per entry and `main` is keyed by SHA.
  **Main's hosted caches**: `app`, `license`, `ee`, `linux-app-check` and
  `linux-app-build` (the last two since #550) run on every `main` push, so
  their caches stay warm. `fuzz` has no regular `main` refresh while
  `preflight` skips it, and keeps its PR-scoped writes. `linux` is skipped on
  a queue-tested push too, and ran hosted on queue runs from #551
  (2026-10-09) until 2026-12-09, when queue runs moved to the guest pool
  with pull requests, so its `main` entry comes from `linux-hosted-cache.yml`
  instead, kept warm for the failover (`build/ci-runners.md`); hosted queue
  runs restored it as an exact hit (`full match: true` on 2026-10-10).
  **Go-public (PRD REL-1): revisited 2026-12-12, no change.** The revisit asked
  whether `main` keeps warm hosted caches for the lanes a public repository
  runs hosted. At the flip a fork's pull request runs every lane it runs
  hosted (the fleet item below) and restores `main`'s entries; a cache it saves
  is scoped to its own merge ref, which neither `main` nor another pull request
  restores ([GitHub's cache-access rules](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache)).
  So a fork adds no write path into `main`'s caches, and a lane with no warm
  hosted `main` entry (`fuzz`, and the lanes `main` runs on owned hardware)
  costs a fork's run time, not coverage. Anyone who can open a pull request
  can read `main`'s caches (the same page), so they hold only what a public
  tree builds. `main`'s entries are rust-cache's `~/.cargo/bin`, cargo
  registry, git dependencies and target dirs; a
  `cargo-about` binary; and the Firecracker and Windows guest kernels.
  `ci.yml` writes them on pushes to `main` (its bundle jobs, the Windows guest
  kernel's among them, only on a dispatch on `main`); `linux-hosted-cache.yml`
  writes the `linux` lane's rust-cache entry, and `fuzz-explore.yml` its own,
  `cargo-fuzz` included, on its schedule. `branch-bundles.yml` only restores,
  `release.yml` neither restores nor saves one, and no other workflow saves a
  cache.
- **Merge queue on `main` — ENABLED 2026-10-09 (the S3 drill record)**: the
  queue is ruleset `24759463` ("main — merge queue", `~DEFAULT_BRANCH`, no
  bypass actors): MERGE, build 3, merge 1 (min 1, no wait), ALLGREEN, check
  timeout 120 min (GraphQL reports 7200 s), requiring `ci-gate` (app 15368,
  strict off). Created `disabled` at 00:59Z and `active` at 01:00:39Z.
  Classic protection separately requires `windows`, `linux`, `macos` and
  `ci-gate` (app 15368, strict off; signatures on, approvals off), so `ci-gate`
  stays required with the ruleset disabled. The signatures requirement was
  lifted for #619's merge alone, on 2026-10-23, and re-enabled right after it
  ("Signed commits on every branch", below). Rebase merging is off (merge
  commits on, squash off, auto-merge off): a rebase or squash landing would
  make `changelog.mjs assemble` refuse its fragment.
  **How to merge**: `tools/fleet/enqueue.sh <pr> --head <approved sha>
  [--watch]` (`tools/fleet/README.md`; `--head` is required and is the full
  40-digit SHA, since a prefix can be ground for). It refuses a draft, a PR
  that is not OPEN, MERGEABLE and CLEAN on `main`, one already queued, and one
  whose head is not exactly the approved SHA, and enqueues with that head as
  `expectedHeadOid`; `--watch` waits for MERGED, an ejection or its 3 h
  deadline. After exit 3 (the deadline) or 4 (a failed enqueue call whose
  outcome is unknown), `--resume` picks the watch back up and never
  enqueues: a PR that left the queue unmerged is refused, since enqueueing
  it again needs a fresh approval. The fallback is the same call by hand, with the
  PR's node id (`gh pr view <pr> --json id`) and all 40 characters of its
  head:

  ```sh
  gh api graphql -f query='mutation($id:ID!,$oid:GitObjectID!){enqueuePullRequest(input:{pullRequestId:$id,expectedHeadOid:$oid}){mergeQueueEntry{position state}}}' \
    -f id=<PR node id> -f oid=<full head sha>
  ```

  `gh pr merge` cannot enqueue here: gh 2.101.0 sends
  `enablePullRequestAutoMerge`, which is refused while auto-merge is off
  (cli/cli#13398). The call returns at enqueue, so keep the branch until the
  PR shows MERGED; an ejected PR still needs it (merged branches
  auto-delete). The UI's merge button enqueues. A queued PR's branch
  cannot be pushed (GH006, below): dequeue it with `dequeuePullRequest`, then
  re-review and enqueue again with fresh words. **Hotfix or rollback**: dequeue
  every entry, then set the ruleset's `enforcement` to `disabled`; `ci-gate`
  stays required. If the guests are the outage, unset `LINUX_RUNNER` (and
  `LINUX_APP_RUNNER` when it points at the pool): PR and queue runs queued
  after the unset go hosted and no admin merge is needed. Hosted `linux` was
  green from 2026-10-09 (`build/ci-runners.md`) until queue runs left it on
  2026-12-09; while `LINUX_RUNNER` is set, no routine run tests it (t13/145),
  so a failover can meet a hosted-only red. A job's runner is
  chosen when the job is queued: a queue entry whose `linux` job is already
  waiting is dequeued and enqueued again with fresh merge words (cancelling
  its run also ejects it), or it waits out the queue's 120-min check timeout.
  The queue-off fallback is serial direct merges: a PR only
  when main is in its head and every check is green, `gh pr merge N --merge
  --match-head-commit <sha>`, taking main between merges (the gitignored
  2026-10-02 merge-in-order script; while the ruleset is active it stops with
  "merge refused").
  **The drill**, 2026-10-09 (merge freeze from 23:35Z on 10-08; main
  `c52ff0fc` → `02eb34a8`), seven throwaway or harmless PRs (A #552, B #553,
  C #554, D #558, E #555, F #556, G #559):
  - *Head pin (i).* A stale `expectedHeadOid` was refused ("expected head oid
    does not match the current head oid", `UNPROCESSABLE`) and the queue
    stayed empty; the current SHA created the entry. A push to the queued PR's
    branch is refused server-side: "GH006 … Branches that are queued for
    merging cannot be updated. To modify this branch, dequeue the associated
    pull request." A queued head cannot change. An entry's `headCommit` is its
    queue commit; the pin shows as `pullRequest.headRefOid`.
  - *Landings (a)–(c).* D, A, B and F each landed as exactly the queue commit
    its run tested (`98877b11`, `07f17519`, `0e11c631`, `02eb34a8`), one push
    run per merge, subject `Merge pull request #N from …` with the PR title as
    the body, committer GitHub, verification `valid`. Queue refs are
    `gh-readonly-queue/main/pr-<N>-<base sha>`, the base being main or the
    queue commit of the entry ahead. Every queue run that got past preflight
    (D, A, B, E, both of F's) carried `ci-gate`, `linux`, `macos` and `windows`
    from app 15368 (C was never built; G stopped at preflight), and
    `review-probe`'s filter read "no listed path changed" every time (no fetch
    fall-through).
  - *Push runs (d).* Each named its queue run ("merge_group run 37869134009
    passed ci-gate on 98877b11… — the queue tested this commit; skipping.") and
    skipped exactly the eight may-skip lanes; preflight,
    guest-image-firecracker, `app`, `license`, `ee`, `linux-app-check` and
    `linux-app-build` ran green, and every producer passed (37870286158,
    37872309393, 37872310961, 37875077963).
  - *Ejections (e).* C, enqueued behind A and B with a conflict against A,
    could not be built (`UNMERGEABLE`) and was removed by
    `github-merge-queue[bot]` when A landed, 14:53 later; A and B built
    concurrently and landed. E carried a merge_group-only `docs-tracker` step
    that fails unless F's marker is in the tree. Its `ci-gate` failed at
    02:17:46Z and it was removed 23 s later. F, enqueued at E+6:03, had its
    first run, on E's queue commit, mid-`linux` at that instant; F was rebuilt
    on main without E within 3 s and landed. The superseded first run was not
    cancelled and finished green 5½ min later. E never reached main.
  - *Skip directives (CQ1, G).* A directive in the PR title fails the PR
    preflight ("the PR title carries a push-skip directive"). G was retitled
    clean, pushed and went green, then retitled back without a push: no new
    run, checks unchanged. Enqueued so, its queue commit's message was `Merge
    pull request #559 from …` / `drill G [skip ci]`. GitHub still ran the queue
    run, whose preflight refused it ("commit 597c4d43… carries a push-skip
    directive"); `ci-gate` went red, G was removed when F landed and never
    reached main. A directive in a commit message suppresses even the PR run
    (#557, a drill slip), and such a PR can never be enqueued.
  - *Claude review (f):* not exercised; the review is `issue_comment`-only and
    no run in the window had another event.
  - *Timing (g), (k).* A queue run took 13:52–14:53 from creation to
    `ci-gate`, set every time by `linux` (guest image 4:32, then 8:47–10:02 on
    a guest); enqueue to landed was 14:34 for D and 15:18/15:16 for A/B in one
    generation. The references: 10-02's serial script (≈ 26 min per merge, on
    the old runner map) and 10-08's batch direct merges (≈ 0, untested
    combinations). fulla serialized `macos` and `ios` across entries (A's
    `macos` waited 4:44 behind B's) and saga `windows` (2:56), both off the
    critical path.
  - *Hosted lanes (h).* Every run restored main's entries as exact hits: `app`
    ~0:50, `license` ~0:45, `ee` ~1:05, `linux-app-check` 3:40–5:45,
    `linux-app-build` (unoptimized since #550) 6:40–8:40.
  - *Live tier (j).* `live_boot_handshake_exec_and_mac_stack` passed in
    2.401–2.513 s in all six queue runs that reached `linux` (D, A, E on
    syn-1; B and both of F's on hlin-1), with no handshake timeout.
  - *`linux` waits (l).* Queue runs waited 0:01–0:02 for a guest; PR runs a
    median 6.6 min and at most 21:11, the seven drill PRs having opened at once
    on two guests.
  - *Change filters.* A queue entry's filter compares it with the entry ahead
    (`merge_group.base_sha`), not with main: F's first run, on E's queue
    commit, read "no listed path changed" for `fuzz` and `ios`, while E's own
    run ran both. Each change's paths are tested on a tree holding everything
    ahead of it, and an ejection rebuilds the entries behind it against the new
    base. A lane its filter skips relies on that filter's path list being
    complete, exactly as on a PR run.
  **Owed**: `tools/release/verify-close.sh` at the first bump through the
  queue; (b)'s fragment half (`changelog.mjs preview` printing the
  `([#N](…))` link) at the first landing that carries a fragment; the PR
  `linux` wait under the queue (p90 and worst over about three days) against
  the 10-05–10-08 baseline (p90 20.4 min, worst 62.4); a nightly
  Firecracker live tier on `main`, if the gap R9 accepted ever bites (the
  tree that landed ran no live tier from #551's hosted queue runs on
  2026-10-09 until queue runs moved to the guest pool on 2026-12-09; the gap
  reopens only while `vars.LINUX_RUNNER` is unset, the failover), or at
  go-public; pruning superseded `main` rust-cache keys per
  job in `cache-cleanup.yml`; cancelling a queue run its entry's rebuild
  superseded (GitHub leaves it running: F's held hlin-1 for 5½ min after E's
  ejection, time a PR's `linux` could need; a `merge_group` concurrency group
  keyed on the PR number is the likely fix); and the review workflow's `delta`
  refusing a valid base (`grep -q` under `pipefail`).
  **Index-collision observation** (once #564's slot-stable tracker index
  lands): the drill is observational, on real work rather than throwaway
  PRs. The first real pair of PRs that both touch a tracker index
  (`docs/future/README.md` or `docs/decisions/README.md`) is enqueued
  together on purpose, and index ejections are counted over the next ~60
  merges (expected zero). The pair, the count and any ejected PR go in this
  record.
- **Signed commits on every branch — ruleset `25714354`, ENABLED 2026-10-23
  (owed t9/21)**: "all branches — signed commits", target `branch`, include
  `~ALL` with no exclusions, enforcement `active`, no bypass actors, one rule
  (`required_signatures`); created 10:13:54Z (GET, 2026-10-23). It exists
  because a `git commit-tree` + `update-ref` rewrite on gortyn/phase-8 left
  two unsigned commits, which reached `main` in #619's merge `c7acab73` and
  stay in its history by decision. The audit note and the residual are
  [`owed/release-readiness/t9/21`](prds/release-readiness/owed/t9/21-a-plumbing-rewrite-skips-commit-signing-and-the-commit-msg-hook.md).
  Classic protection's `required_signatures` on `main` ("signatures on",
  above) stays on as well. It was lifted for #619's merge alone, with the
  operator's approval, and re-enabled right after it (GET `enabled: true`).
  **The drill**, 2026-10-23, on a throwaway branch:
  - A push of the existing tip `8fffbcc3`, whose history holds the two
    unsigned commits, was ACCEPTED. So the rule checks the commits a push
    adds, not their ancestry. An ancestry check would refuse every branch
    cut from `main`, whose history holds 462 commits with no signature, the
    pair included.
  - A new unsigned commit (`git commit-tree` on `8fffbcc3`) was REJECTED:
    "GH013 … Commits must have verified signatures. Found 1 violation".
  - The branch was deleted.

  There is no local pre-push check and no CI job: the ruleset refuses an
  unsigned commit on every branch at push time, and the fix is to re-create
  it signed and push again: `git commit --amend -S` for the newest commit;
  an older one needs a rebase, and a rebase across a merge of `main` can
  copy main's commits (owed t9/21; a local check was built and dropped).
  **Rollback**: set its `enforcement` to `disabled`; never delete it, so its
  id and config survive for the re-enable. `main` then still requires
  signatures through classic protection; every other branch has no check.
  **Owed**: the first merge-queue landing under the ruleset. None has
  happened yet: #619 landed at 10:13:13Z, 41 s before the ruleset was
  created. The queue's merge commits are GitHub-signed and verify `valid`
  (`c7acab73` does). If one trips the rule anyway, set it `disabled` and
  record that here.
- **Self-hosted Apple-Silicon AVF CI (PARTIALLY DISCHARGED — capability
  proved; recurring lane still open)**: fulla carries `avf` only on the
  definitive replacement verdict, workflow run `32515611909` at `df5b9c2`
  (both live suites selected, zero scoped skip markers, canonical in-guest
  exec evidence, immutable guest-artifact id in the Cargo input path). The
  complete instrument history and superseded verdicts are in
  [`self-hosted-ci-runner-macos.md`](build/self-hosted-ci-runner-macos.md);
  availability alone never claims the label. `runner-selftest.yml` with
  `avf: true` remains a manual capability verdict, not a public-PR lane. The
  open work is a recurring `macos-avf` tier using `scripts/gate.sh avf`, or an
  explicit decision to retain the local pre-push/phase-close gate. At
  go-public, a fork's pull request's own runs are hosted and it is never
  enqueued, so no fork's job reaches fulla except through the residual the
  fleet item's flip part states (below); before outside contributions are
  accepted, any fulla workflow must follow the fleet cutover below: reviewed
  main-ref code only, never `pull_request` or `merge_group`. **Go-public
  (PRD REL-1, the source gate):** this item's public-repository part is the
  fleet item's flip part, which covers fulla as it covers every self-hosted
  runner; the recurring `macos-avf` lane, or the decision to keep the local
  gate, is Gate RELEASE's.
- **Spike compile gate (`spikes/iroh-mesh/`) — add a `spike-build` CI job**: the mesh
  spike is a deliberately-quarantined SEPARATE workspace (its own `[workspace]` root,
  outside `cargo build/clippy/test --workspace` — which since the 2026-08-07
  mesh-default flip is itself the mesh lane) so
  iroh's large transitive tree + the `unstable-custom-transports` feature stay out of the
  root `Cargo.lock`. The cost of that quarantine: the recorded-run harnesses (`m11`…`m44`)
  have **no compile gate**, so they silently rot when the graduated product wire evolves.
  This bit at byzantion/4.4: byzantion/4.2 grew the a2a response oneof with `QueryPools`,
  which left the CLOSED `m34` bin's `present()` match non-exhaustive — undetected until the
  4.4 work ran `cargo build` on the whole spike and found it wouldn't compile at all
  (fixed with a one-line match arm in the 4.4 spike commit). Before release, add a
  lightweight **`spike-build`** CI job (`cargo build` + `cargo clippy` the spike on the
  existing `ubuntu-latest` runner, `--manifest-path spikes/iroh-mesh/Cargo.toml`) so this
  class of rot is caught at the PR that introduces the wire change. This is the
  low-commitment, reversible fix — NOT a full workspace graduation (which would drag iroh +
  the unstable feature into every workspace build, the exact pollution the quarantine
  prevents; and the harnesses can't be CI-*run* anyway — they drive a live fleet + a phone).
  The product mesh code (`proxenos-mesh`/`-endpoint`/`-daemon`/`-agora`/`-mesh-cert`) is
  already graduated + gated by the mesh lane; the trigger to graduate a further spike
  component stays what it's always been — *it needs to ship as a product crate* (the
  `proxenos-agora` precedent at byzantion/2.1). **Disposition (release-readiness
  T9b, 2026-10-12): superseded by the `spike check` step, `check` kept, no clippy.**
  The rot this item names is now caught: the `linux` job's spike step and
  `scripts/gate.sh` run `cargo check` on the spike's lib plus the four targets the
  ceremonies run (`mesh-root`, `verify_snapshot`, `verify_grant_set`,
  `dump_members`). Clippy adds nothing as a gate: without `-D warnings` it only
  prints, and with it a dead experiment bin would red unrelated PRs, which the
  quarantine exists to prevent.
- **Self-hosted CI fleet — no fork's pull request reaches it when the
  repository goes public; the full cutover before outside contributions are
  accepted**: the private-repository speed lanes currently use persistent
  repo-scoped runners and warm writable state. The work is split in two (PRD
  REL-3, rr-rel3-split-1):
  - **At the flip (the source gate, REL-3's flip part):** the runners may stay
    for same-repository branches and the merge queue, while a fork's pull
    request's own runs are hosted and it is never enqueued. Step 6's approval
    setting is on; every `pull_request` job routes a fork's pull request to a
    GitHub-hosted runner, as the workflow files show (done in `ci.yml`: each
    lever reads `preflight`'s `self_hosted_ok`, false for a fork's pull
    request; [`ci-runners.md`](build/ci-runners.md)); a wanted outside change
    is re-pushed as an internal branch after review, and
    `tools/fleet/enqueue.sh` refuses a fork's pull request; `preflight` fails
    a merge-queue run whose newest entry is a fork's pull request, or cannot
    be read, before any job reaches owned hardware (the stated residual: a
    pull request enqueued behind a fork's before that fork entry's run fails,
    a window of minutes, runs on owned hardware with the fork's change in its
    tree); no `pull_request_target` job checks out the pull request's code;
    and a fork's run is never approved while a self-hosted label exists. That
    routing and that tripwire are not themselves the control: a fork's run,
    and a queue run holding a fork's change, execute the workflow files in
    their own tree, so a fork that edits `preflight`, or adds a workflow,
    defeats the tripwire; never enqueueing a fork's pull request, and the
    self-hosted runner cutover below, are the only controls against a hostile
    one. The web page's merge button also enqueues, and it passes over
    `enqueue.sh`'s refusal: never use it on a fork's pull request. The proof,
    the operator's step from an outside account after the flip: a synthetic
    fork pull request's own run is hosted only, or none until approved; until
    then, the queue tripwire's proof is `scripts/ci-gate-table.py`'s route
    rows.
  - **Before outside contributions are accepted (Gate RELEASE, REL-3's
    contributions part):** perform one fail-closed cutover (steps 1–6), or
    make every self-hosted runner a contribution's job can reach disposable
    per job (step 5; the PRD's REL-3 names when such a runner may hold a
    test-mesh seat):

  1. Delete/unset **all five routing variables**: `LINUX_RUNNER`,
     `LINUX_APP_RUNNER`, `MACOS_RUNNER`, `IOS_RUNNER` (fulla's second lane,
     since 2026-10-08), and `WINDOWS_RUNNER` (routed to saga since
     2026-09-21); also delete or clear `LINUX_POOL_MEMBERS` so the scheduled
     matrix cannot address pool members directly.
  2. Make every `pull_request` and `merge_group` gate structurally
     GitHub-hosted; do not rely only on an unset variable. (`merge_group`
     runs now reach the same `vars.*_RUNNER` selectors as PR runs do.) Verify `linux` →
     `ubuntu-latest`, `linux-app-build` → `ubuntu-22.04`, `macos` → `macos-15`,
     `ios` → `macos-26`, and `windows` → `windows-latest`. `ios` runs the
     same tests on the same iOS 26.5 runtime on either arm, but hosted builds
     with that image's Xcode 26.6 and 26.5 SDK where fulla uses Xcode 27.0,
     and nothing exercises the hosted arm while the lane is routed: re-check
     that the image still carries the deployment target's runtime at the
     cutover. **Windows loses no coverage at the
     cutover:** the hosted arm has run the full hermetic gate — clippy with the
     prover, nextest, doctests, rustdoc — since #321, so no trusted-hardware
     tier or disposable worker is needed to preserve it. Any OTHER lane whose
     hosted fallback is weaker must still record that coverage change rather
     than hide it.
  3. Stop/disable each runner through the trusted OS service manager and remove
     every **repository-scoped** runner registration through GitHub Settings or
     API. Clearing labels or variables is scheduling, not authorization. After
     a runner has executed workflow code, do not execute its writable
     `config.sh`/`config.cmd` as an administrator merely to remove it. **The
     Windows half is NOT done:** saga (runner id 27, registered 2026-09-21)
     is a live repo-scoped runner. baldur's retirement (M6.5 in
     `docs/build/self-hosted-ci-runner-windows.md`) is the tested recipe:
     disable then stop the service via `Set-Service`/`Stop-Service` over
     `-EncodedCommand`, wait for the runner to report offline, then DELETE its
     id through the API.
  4. Owned hardware may return only as an organization runner-group tier
     restricted to exact reviewed workflows and code already on protected
     `main` (protected-main `push`, or `workflow_dispatch` hard-bound to
     `refs/heads/main`). It must never check out a PR ref or consume a
     PR-produced executable artifact. Persistent warm state is acceptable only
     inside that one trusted domain; these jobs are post-merge/manual evidence,
     not required PR checks. Bundle producers remain hosted permanently.
  5. If a required PR check genuinely needs owned hardware, the worker is a
     **fresh disposable machine per job**: JIT/ephemeral registration plus VM
     or host destruction or restoration from a trusted clean image, no reused
     writable HOME/workspace/toolchain/cache, and no mounted host credentials.
     `--ephemeral` removes the runner registration after one job; it does not
     clean reused hardware. Put untrusted workers on an isolated network that
     denies the management plane, RFC1918/home/corporate LANs, cloud metadata
     endpoints, and other sensitive services; allow only the egress required
     for GitHub and declared dependency sources.
  6. Set fork-PR workflow approval to
     **"Require approval for all external contributors"** (Settings → Actions →
     General; REST value `all_external_contributors`), so no workflow runs on an
     outside contributor's PR until a maintainer approves it (rr-w1-3,
     2026-11-05).

  Cutover acceptance (before outside contributions): the repository-variable
  API shows all six variables absent or empty; the repository runner API shows
  no repo-scoped registrations; the nightly jobs are skipped; an ordinary PR
  control shows every required job on GitHub-hosted runners; and no workflow
  reachable from `pull_request` or `merge_group` contains a self-hosted
  selector. Then, before accepting an external contribution, repeat the
  routing proof with a synthetic fork PR and merge-queue entry. See
  the fleet design in
  [`self-hosted-ci-runner.md`](build/self-hosted-ci-runner.md).
- **A separate GitHub identity for agent sessions (before the first tagged
  release or before outside pull requests open, whichever comes first;
  rr-go-public-set-2, 2026-12-15, replacing the go-public deadline of rr-w1-3
  and rr-w1-4, both 2026-11-05)**. Agent sessions push as the operator's
  GitHub login, so no
  ruleset bypass, environment reviewer or tag rule can tell an agent's action
  from the operator's. Today a `v*` tag, a `desktop-release` approval and a
  Release publish are guarded from agents only by
  `.claude/hooks/git-destructive-guard.py`, which stops mistakes, not attacks
  (`docs/build/release.md`). The fix: move agent sessions to their own account
  or GitHub App, with no ruleset bypass and no environment-reviewer role. The
  hook's release rules then become a backstop. **Accepted risk (2026-12-15):**
  the repository goes public with this gap open. Until the separate identity
  lands, the hook above stays the only guard against an agent doing any of
  those three.
- **The Rust toolchain is PINNED (1.98.0) — bump it deliberately, and read the
  beta canary before you do.** `rust-toolchain.toml` carried
  `channel = "stable"` until 2026-08-20, which *floats*: a probe step added to
  every lane measured FOUR compilers in use at once — mac 1.95.0, odin and
  Mjolnir 1.96.0, the `linux-app-build` container 1.97.1 (which nobody had
  recorded), hosted runners and the `linux-vm` pool 1.98.0 — so a green local
  gate and a green `remote-gate` were green on
  **different compilers** — quietly undercutting the reason the fleet lane
  exists. It surfaced as the red `ee` job on #235, where
  `clippy::result_large_err` tripped on a file byte-identical to `main`.
  Proxenos ships signed binaries and carries vendored `unsafe`, and
  `assets/base-image/build.sh` already ties artifact bytes to the rustc
  version, so the compiler is a declared input. The file now carries the
  channel, the components **and** both musl targets, and is the *single*
  declared toolchain input: CI reads it instead of installing its own (the 11
  `dtolnay/rust-toolchain@stable` call sites became a
  `rustup show active-toolchain || rustup toolchain install` step, which also
  dropped a third-party action from 11 supply-chain positions).
  **Cadence:** move to a new stable within ~2 weeks of its release. **Read the
  `Toolchain canary` workflow first** (`.github/workflows/toolchain-canary.yml`
  — `beta-linux` + `beta-windows`, weekly on Mondays, plus
  `workflow_dispatch`). It lives on a SCHEDULE rather than in `ci.yml` on
  purpose: a new lint is a time-triggered fact, not a tree fact, which is the
  same split this file already ratifies for the dependency-advisory lane.
  Because it gates nothing by construction, it carries no `continue-on-error` —
  a red scheduled run IS the alarm, and muting it would leave a canary that
  cannot chirp. **Procedure:** edit the
  one `channel` line, sweep locally BEFORE pushing with
  `cargo +<version> clippy --workspace --all-targets -- -D warnings` (here
  with `--features proxenos-prover/smt`, for the prover's SMT code) plus the
  same over `--manifest-path ee/Cargo.toml` (ee/ is not covered by
  `scripts/gate.sh` and is where the drift bit) and over
  `--manifest-path ios/mesh-cert-ffi/Cargo.toml` (CI's `ios` lane holds it to
  `-D warnings` on a toolchain PR), then let each seat self-heal —
  rustup tops up the toml's components and targets on the first `cargo`
  invocation, so no per-machine `rustup target add` is needed. (The one
  exception is the two iOS targets, which the toml does not list: the `ios`
  job adds them itself on its first run, and a Mac building the app by hand
  gets them from `build-ios.sh`.) A toolchain
  change invalidates every cargo fingerprint, so `cargo clean` per seat before
  the first rebuild — this repo's `target/` has reached ~650 GB. Then
  `rustup toolchain uninstall <previous>` on the persistent seats and CI
  runners: each pin leaves its predecessor installed (~1.5 GB once both musl
  targets are attached) and nothing reaps them. Windows-only
  lints are structurally invisible to a mac- or linux-side sweep — the
  `windows` and `beta-windows` lanes are the instrument there. **This is NOT
  the MSRV.** `rust-version = "1.92"` is the separate "oldest we support"
  promise. **CI enforces it since release-readiness T9b (2026-10-12):** the
  required `msrv` job (ci-gate) runs `cargo +1.92.0 check --workspace
  --locked` at the root and in `ee/`. Since 2026-10-14 (operator ruling) it
  skips pull requests: it runs on queue entries and on a push to main that
  `preflight` could not prove tested (a direct merge, the queue-off
  rollback), and ci-gate accepts it skipped on a pull request and under the
  push-skip rule (a push whose tree the queue or the PR already tested). It
  proves compilation only, on Linux: not the tests, the `desktop` feature,
  macOS or Windows. Because of `--locked`, only a PR that edits a lockfile
  can break it, and that PR's queue entry goes red. The two ways out are to
  hold the dependency back or to raise `rust-version` in that PR, and raising
  it is the operator's ruling.
  **The canary was RED on both lanes the first time it ran (2026-08-20)**, and
  this is the open item it found: beta 1.99.0-beta.1 raises
  `clippy::double_must_use` in both workspaces, originating inside the
  `async_trait` attribute macro rather than in code anyone here wrote.
  Deliberately NOT silenced to make the lane green: a repo-wide `#[allow]` for a
  macro-raised lint would also suppress every genuine future instance, which is
  the "green because the check was weakened" failure this whole change exists to
  avoid. The real decision is upstream-or-allow, per site, taken before 1.99
  goes stable — that is the several weeks of warning the lane is for. Until it
  is taken, expect the weekly canary run red and read its log rather than
  assuming it is stale.
- **`release.yml` had never run, and its `guest-image` job still cannot finish
  on a hosted runner (QEMU/binfmt).** Dispatched for the first time on
  2026-08-20 (`gh workflow run release.yml --ref <branch>` — safe to repeat:
  every publish step is gated on `refs/tags/`, so a branch dispatch builds but
  cannot release). *(2026-11-06: the dispatch trigger is gone. The signing
  secrets moved to the `v*`-only `desktop-release` environment (rr-w1-2), so a
  branch run could no longer sign; see `docs/build/release.md`.)* The job's premise — "run the same `assets/macos-guest/`
  `build.sh` standalone on a Linux runner" — had never been executed, and it
  fails for reasons that are invisible on the only machine that ever ran that
  script: a developer's Apple-Silicon mac, where Homebrew supplies the tools
  and Docker builds `linux/arm64` natively. Three environmental gaps, in the
  order they surface. Two are fixed; the third is NOT, and blocks a real
  release:
  1. **FIXED** — the job installed only `zstd`, but the entrypoint pulls
     `proxenos-proto`, whose build.rs needs `protoc`.
  2. **FIXED** — `appimage-linux` took `protobuf-compiler` from apt on
     ubuntu-22.04 (3.12, below the >= 3.15 that proto3 `optional` needs); it now
     uses `taiki-e/install-action`, the split `ci.yml` already makes.
  3. **FIXED for function, OPEN for byte-honesty (2026-08-21)** — `[2/7]
     building rootfs + builder images (linux/arm64)` died with
     `exec /bin/sh: exec format error`: the AVF guest rootfs is arm64 and the
     runner is x86_64, so Docker needs binfmt emulation registered — which an
     Apple-Silicon host never needed. The job now registers it
     (`docker/setup-qemu-action`, SHA-pinned) before the build, and the
     evidence run the original deferral demanded was executed rather than
     patching blind. What two same-commit branch dispatches showed
     (runs `32458591174` / `32458599605`, ~9 min each, 2026-08-21):
     - **Functional: PASS.** A CI-emulated image was embedded locally via
       `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` and, with signed test binaries
       on a real Apple-Silicon host, passed the live AVF boot round-trip
       (`native_macos_vm::vm_create_destroy_round_trip` — kernel boot, ext4
       root mounted RO with the pinned all-zero UUID, control channel
       established) AND the exec-in-guest happy path
       (`live_macos_happy_path_create_exec_destroy`, in-guest bun 1.3.14).
     - **Determinism: NOT byte-identical.** The two dispatches differ:
       `initrd.img` and `rootdisk.raw` diverge, `vmlinuz` identical, member
       sizes identical. Observation, not cause: the prior same-host
       reproducibility validation ran on a machine whose Docker layer cache
       could have supplied identical rootfs layers to both runs, and two
       fresh CI builders share no cache.
     - **The discriminating control (run 2026-10-17, release-readiness/T9,
       on thor, Docker Desktop 29.8.2, native arm64, tree `36116b62`).** Two
       back-to-back `--no-cache` builds differ exactly as the CI pair did:
       `initrd.img` (`28622a15…`, 17,296,748 B vs `33e37c34…`, 17,296,749 B)
       and `rootdisk.raw` (`5e78c7e6…` vs `0be6805a…`); `vmlinuz`
       (`56c8140b…`) identical. A cache-warm pair right after is
       byte-identical (archive `5746d072…` twice). So the variance is latent
       in the recipe under a cold layer cache, NOT introduced by emulation.
       The cold pair's per-file diff (debugfs `rdump`, `diff -rq`, `ea_list`)
       has ONE differing rootdisk file, `/etc/machine-id` (written at
       package install), and no xattrs; the two initrds unpack to identical
       trees and first differ at byte 11, the newc cpio header's inode
       number. The initrd is generated by initramfs-tools during the
       Containerfile's kernel install, where `SOURCE_DATE_EPOCH` is unset;
       trixie's `mkinitramfs` (0.148.4) passes `cpio --reproducible` only
       when it is set. `--no-cache` is not a full cold build: the base
       images pulled by digest stay local, which is intended. No fix is
       made here. The operator ruled on 2026-10-18 (paraphrased) that
       release images get the recipe fix (the machine-id and the initrd;
       `owed/release-readiness/t9/02`), not an arm64 runner.
       2026-12-27: a release builds the macOS guest on an arm64 runner after
       all, approved by the operator with the plan for rebuildable guests
       (`rr-253-answer-1`, `owed/release-readiness/t9/163`). The recipe fix
       stays.
     Consequence: the per-merge dev-bundle lane may trust emulated images —
     each bundle's image is self-consistent, proxd unpacks it again when its
     SHA-256 changes, and the functional proof above covers boot + exec — but **for a
     tagged release the byte-honesty half stays open**: the control has run
     (above), and `docs/build/base-image.md` now states the measured
     same-host, cache-warm contract; the recipe is fixed
     (`owed/release-readiness/t9/02`, PR #990); before trusting a tag, build
     the tag under the ruled mirror policy: a `snapshot.debian.org` pin for
     the tag's build, or its shas published within the mirror window
     (2026-10-18; dev builds stay unpinned). The
     emulated-against-native comparison ran on 2026-12-22: the content of
     one file differs, the entrypoint, which is compiled outside the container
     (`owed/release-readiness/t9/02`, its Bounds). Two causes are measured there:
     the `rust-src` component, and the platform that the compiler runs on. An
     arm64 runner would not remove the difference by itself: with no `rust-src`
     on either side, a Mac and an arm64 Linux container give different bytes.
  Until (3)'s byte-honesty half is closed, treat a tagged release as
  unproven. *(2026-12-27: `release.yml` now builds both guests with Debian's packages
  of one committed day and a compiler container of ours, the macOS one on an arm64
  runner, and makes no draft unless a rebuild on fresh machines gave the same bytes.
  The half stays open until a tag has run so: `owed/release-readiness/t9/163`.)*
  (The DMG-skip observation below predates the fix: the `release`
  job `needs: guest-image`, and while guest-image failed, a dispatch skipped
  the macOS build outright — which is what the first dry-run showed
  (`release: skipped`). With guest-image green, a branch dispatch now RUNS
  the DMG job, real signing and notarization included — dispatch
  deliberately.) *(2026-12-22: no longer so. Since 2026-11-06 `release.yml`
  runs only for a pushed `v*` tag.)* The AppImage half, by contrast, is
  now proven: `appimage-linux` built a complete, executable AppImage with the
  REAL embedded base image (so the `x86_64-unknown-linux-musl` cross-compile
  ran for real, not behind ci.yml's empty-file hatch) and failed only
  afterwards, at `signing the updater artifact`, on an absent
  `TAURI_SIGNING_PRIVATE_KEY` — the documented no-secrets posture, not a
  defect. So the Linux artifact path works end to end on the pinned toolchain;
  what remains unproven is the macOS/DMG path — no longer blocked by (3)'s
  build failure, but never yet dispatched to completion.
- **Homelab exposure: invalidate the network, THEN scrub, before the repo goes
  public.** The tree and pushed history freely describe the operator's home
  network — LAN addresses, hostnames, hardware, uptime patterns, and
  references to the private infra repo — across
  `docs/future/`, `docs/build/`, `ci.yml` and commit messages. Accepted while
  private, and history cannot be rewritten anyway, so the plan is
  invalidation, not concealment (the same principle as credential rotation):
  re-number the home network onto a fresh `10.x` topology and move SSH access
  onto the mesh, so every published address and access-path detail describes
  a network that no longer exists. Then ONE scrub commit, landing AFTER the
  re-numbering and immediately before the public flip: sweep the working tree
  of RFC1918 literals and private-infra references, state precisely what the
  commit invalidates (addressing, access paths) versus what remains true and
  is accepted as public (hostnames, hardware), and set the go-forward rules —
  no IP literals, hosts by name only, no private-repo references — enforced
  by a CI lint that greps the tree for RFC1918 patterns, not by prose alone.
  Ordering is load-bearing: topology change → scrub commit → public flip,
  with minimal daylight — a scrub that lands while the old network is live
  makes a false claim, and new-topology details committed before the scrub
  line leak the replacement. (The infra repo itself stays private as-is; if
  pieces of it ever graduate into a public platform-style repo, that happens
  well after this gate and under these same rules.)

  **As-built: the lint, ahead of the scrub (release-readiness T9,
  2026-10-15).** `scripts/check-private-addresses.py`, run as a self-test and
  then a tree check in CI's `agent-hooks` job, refuses a NEW private-network
  literal (RFC1918, CGNAT, link-local, ULA) in any tracked text file. It is a
  ratchet: `scripts/private-address-allowlist.tsv` lists each file that
  carries one today, with its exact count, a digest of WHICH literals (so one
  cannot be swapped for a new-topology address) and a reason (evidence, PRD
  and runbook prose). A count can only fall, and the scrub re-pins locally
  and shrinks the list. Per
  the operator's ruling the same day, existing evidence keeps its addresses
  until the re-number, while code and new evidence may not carry one. Code
  and tool fixtures moved to documentation ranges or carry the inline
  `private-address: fixture` marker. The commit-msg and pre-push hooks run
  the same check on new commit messages (pre-push re-reads each pushed
  commit's message, skipping those already on `origin/main`) and on added
  lines. They also read a LOCAL,
  untracked denylist of public infrastructure addresses, which a tracked
  lint cannot list without publishing it. Its populator, and the
  private-repo-reference rule, wait for the infra move (`future/0283`).

  **As-built: the scrub's instrument and the private domain (release-readiness
  REL-2, 2026-12-04).** `--local-tree` checks every tracked path, text file,
  symlink target and binary's bytes against the local denylist alone, and
  names `path:line` and the entry number. It refuses to run without a usable
  list, or when the tracked tree on disk is not HEAD, so it is the scrub
  head's instrument for owed `release-readiness/t13/86` class (A), never a CI
  gate. The commit-msg and pre-push hooks also refuse the seats' private DNS
  domain (t13/86 class (B)) on every added line and path; the script names it
  in plain text (rr-classb-plain-text-1), and its tree-mode arm (CI) refuses
  it outside the exception file below. The pre-push check reads a section
  git shows as binary (a UTF-16 file, a file under a `binary` attribute)
  from its blobs, by the ids on the section's `index` line, never by path.
  A transcript copied from a seat names each host by its bare seat name:
  strip the domain by hand before the commit.

  **As-built: the scrub (release-readiness REL-2, 2026-12-06).** It landed
  after the re-number, and removed from the tree at head what the re-number
  invalidated: home (RFC1918) addresses, the relays' and the entitlement
  host's public addresses, the seats' private DNS domain, a home box's MAC
  address and partial addresses. It also removed the other private values at
  head: home paths on the lines it edited (three one-line records rewritten
  for an address token keep theirs, rr-scrub-trial1-1), the private
  infrastructure repository's name, and the personal signing team id and
  identity. What stays true, and is accepted as public: the seat and host
  names, the hardware, the relays' public host names, and the App Store
  Connect key id (rr-759-r14-3). The sandbox rehearsal's App Store ids,
  which carry the operator's name, were kept at first
  (rr-scrub-r2-q6-2); the later pick rr-759-r14-3 replaced them at head in
  live prose with placeholders. Owed t13/86 lists the files that keep them
  as captured: the Apple-signed test fixtures, the test literals that must
  equal them, and five closed byzantion records (rr-901-classd-picks-1).
  History is not rewritten (REL-10), so every removed value stays in the
  commits before it.
  Closed records whose bytes a validator or a held digest pins keep their
  values. `scripts/private-value-exceptions.tsv` lists them with an exact
  count and the file's sha256 each: class A (a denylisted public address,
  read by `--local-tree`) and class B (the private domain, read by the tree
  mode in text, paths and a binary's bytes). The allow-list keeps the files
  whose private addresses a validator checks byte for byte, the M2.4
  validator's verbatim copy of its record's text, and two range
  specifications.
  `docs/prds/gortyn/results/transcripts/M5-ops-redeploy-mac-dev.txt` keeps
  the personal team id: its digest is held in
  `docs/prds/gortyn/results/transcripts/M5-ops-sidecar.json`
  (rr-scrub-partb-plan-1). Four closed records that nothing pins were edited
  by replacement, each diff exactly the address tokens:
  `docs/prds/byzantion/results/M10.5.1.jsonl`,
  `docs/prds/byzantion/results/M10.6a.jsonl`,
  `spikes/iroh-mesh/results/M1.1.jsonl` and
  `spikes/iroh-mesh/results/M1.4.jsonl` (rr-record-files-replace-1). Two
  more, `docs/prds/byzantion/results/M10.5b.jsonl` and
  `docs/prds/gortyn/results/M6.1.jsonl`, were edited for the team id alone
  (rr-scrub-partb-plan-1), then returned to main's bytes with the rest of
  the evidence the scrub had edited: evidence stays as captured but for the
  edits the project's checks require (rr-scrub-scope-1), so these two keep
  the personal team id, and the M8.5 record and transcript keep their
  partial addresses. The iOS
  project names the company's team id, the value the beta release work
  (#759) carries, so its merge meets the same value; the personal id stays in
  history. The touch-approval spike's build script requires
  `APPROVAL_SIGN_ID` (rr-scrub-partb-q5-1). Each list's counts can only fall,
  by a local `--pin` or a reviewed edit.
- **Old history is published as it stands (PRD REL-10 and SRC-6)**:

  Accepted risk: the founder's personal email appears in .mailmap and as
  author on about 495 early commits. History is not rewritten, because
  evidence records pin commits that must stay ancestors.

  Accepted risk: old commits contain home-directory paths and machine names.
  The current tree keeps the machine names, which the scrub above accepts as
  public, and the home paths named below; history is not rewritten, for the
  same reason.

  Accepted residual (owed `release-readiness/t9/93`, 2026-12-16): that scrub
  leaves home paths in the current tree. About 970 lines in about 230 files,
  nearly all of them evidence results, name the development Mac's home
  directory, which holds its user name; the commits already publish that name.
  These files stay as they are, and a new commit adds no such path. Other home
  and scratch paths are left to the go-public disclosure scan (PRD SRC-4).
- **Dependency-advisory posture: a scheduled loud non-blocking lane; masks are
  loans that clear at the release.** Split 2026-08-07 (the DOMPurify
  GHSA-55q2-fjhq-7xh7 red-wall across every open PR was the forcing case):
  upstream advisories are time-triggered facts, not tree facts, so PR CI keeps
  only the deterministic dependency gates (`cargo deny check licenses` in the
  `license`/`ee` jobs; bans stay warn-informational) and
  `.github/workflows/advisories.yml` owns the advisory feeds — daily cron +
  `workflow_dispatch`, `contents: read`, failing runs email the owner via
  default Actions notifications (no hand-filed issues; ADR 0025 makes issues a
  generated mirror). The lane runs `cargo deny check advisories` on the root
  and `ee/` workspaces, `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`,
  plus `bun audit` (moved wholly out of the `app` job),
  and on failure a zero-authority **remediation probe** runs a conservative
  `cargo update` in the runner's throwaway checkout and answers "is the fix a
  plain lockfile update?" in the run summary — the Rust side gets no auto-PR
  and no write token. The bun side goes one step further but stays
  REPORT-ONLY, with no write token anywhere in the lane (operator ruling
  2026-10-21, reversing the 2026-08-09 self-remediation: bun ≥ 1.4's `bun
  audit fix` makes the fix one narrow command, so a write credential in CI
  no longer bought enough). Its `frontend-autofix` job — mechanical by
  design, fixed templates, no LLM — runs `bun audit fix`, aborts on any
  package.json diff, re-audits (it offers a fix on any strict reduction:
  every advisory left was there before and at least one is gone, operator
  ruling 2026-10-21, so one advisory that needs a person never holds back
  the others; the remaining ones are listed as human-required). It runs
  NO package code (operator ruling 2026-10-21, from #717's delta review):
  every install passes `--ignore-scripts`, which on bun 1.4.4 runs no
  dependency lifecycle script, trusted ones included (measured on bun 1.4.4,
  2026-11-17; also held on 1.4.2; pinned in
  `scripts/advisories/autofix-table.sh`); `bun audit fix` runs none; and
  svelte-check and the build run only in the PR that commits the lock.
  Code running in a main-ref job could take the Actions runtime token and
  save main-scope cache entries that other jobs, self-hosted ones
  included, restore (`owed/release-readiness/t9/18` for jobs outside this
  lane), so bun is not restored from a cache here either. A second job,
  `frontend-autofix-verify`, re-checks the fix job's lockfile from its own
  checkout: the advisory delta; the
  closure guard (every change inside the advisory packages' own dependency
  closure, no `@tauri-apps/*` entry — the npm side moves in lockstep with
  the Rust `tauri` crates — and no key naming a different package than its
  id); and the registry and package-age check below. It then publishes the
  lockfile as the `bun-autofix-verified` artifact and logs its sha256 in
  its own job log. A person takes it with
  `scripts/advisories/fetch-verified-lock.sh <run-id>`, which trusts only
  that job's conclusion and log, never the run summary (the fix job's npm
  code can write there; #717's review), and commits it, signed, as a
  normal PR. The checks verify scope, registry provenance and age, not
  which in-range version or placement `bun audit fix` chose (bun's frozen
  install enforces no ranges; `owed/release-readiness/t9/17`), so the
  person reads the listed changes. The earlier designs failed twice: a
  local `git commit` by the `proxenos-autofix` App was unsigned, so under
  `main`'s required signatures its PRs could not merge (#339; #705, merged
  only as a hand-cut signed copy, #706), and its drop-the-entries
  re-resolve was never narrow — bun discards a lockfile with a dangling
  reference and re-resolves the whole tree (#339: ~50 packages under
  1.3.14; #706: 53 of 109 under 1.4.2, `@tauri-apps/api` 2.11 → 2.12
  against the 2.11 crate, `lockfileVersion` 1 → 2). The lane no longer
  uses the App; keeping or retiring it, and its secret, is the operator's.
  `scripts/advisories/` carries the guard, the audit delta, the registry
  and age check and their offline table. Dependabot
  (2026-08-08): alerts + security updates are toggled ON repo-wide and work
  END-TO-END for Cargo (full transitive graph; the five 2026-08-08 alerts
  fired and auto-resolved on the fix merge), but the bun entry in
  `.github/dependabot.yml` is a FORWARD SCAFFOLD — GitHub has not shipped
  bun security updates (the 2025-02 GA is version-updates only) and
  bun.lock is not a dependency-graph source, so the bun graph gets no
  alerts and no PRs from Dependabot today; the grouping config lights up
  when upstream ships. Cargo security-update PRs are split by whether CI
  can check one before it merges (`dependabot.yml` gives each directory's reason, and
  `scripts/check-lockfiles.sh` fails a tracked `Cargo.lock` that is in
  neither cargo entry or in both). From 2026-08-08 the ignore-all entry
  covered only `/`, so every other standalone lockfile quietly got PRs
  (#531/#532). Since 2026-10-08 the root, `ios/mesh-cert-ffi`,
  `spikes/context-delta`, `spikes/iroh-mesh` and `third_party/*` are
  excluded, and `ee/`, the broker fuzz package and the seccomp-probe
  fixture get grouped security PRs. The fixture qualifies because CI's
  linux job sets `PROXENOS_REQUIRE_SECCOMP_PROBE`: a probe test that gives
  up without running the probe (a failed build included) fails there
  instead of skipping green. For the root: Dependabot, plain `cargo update`
  and a targeted `cargo update -p` all re-roll wide-range lock edges (one z3
  bump re-pointed 23, 14 of them windows-sys, 2026-10-08; #791's updater and
  `nix` bumps left 15 flipped). While the graph held two
  windows-crate generations, that re-rolled wmi's `windows-core` edge into a
  Windows-lane-only cold-cache compile break (PR #187 was the exhibit). So root
  remediation stays a reviewed `cargo update`, with flips found by diffing each
  package's dependency list (a name-and-version diff can't see one). Which flips
  get hand-rebound (operator ruling on #791, 2026-10-30; it replaces rebinding
  every flip): accept the resolver's `windows-sys` generation choices, and
  rebind `windows` / `windows-core` pairs and any edge with a real hazard, each
  with its reason, guarded for the pairs by proxenos-audit's
  `cargo_lock_windows_family_edges_are_consistent` tripwire. Since #791 the
  graph holds one `windows` / `windows-core` family, 0.62, because `tauri` 2.12
  left 0.61, so wmi's pair agrees until a dependency brings a second version of
  either crate back. The lock carries three hand-rebinds since 2026-12-26:
  `prctl` to `nix` 0.31.3, on the `libcontainer` path (the resolver picks 0.29;
  0.31.2 can't remain, because `zip` 9.0.5 needs ^0.31.3), `prost-build`
  to `heck` 0.4.1 (proto codegen's identifier casing goes through it), and
  `tempfile` to `getrandom` 0.3.4. The last two are build inputs of the guest
  program: with `heck` 0.5 and `getrandom` 0.4 its bytes change, though the
  generated proto code does not. The next `cargo update` can re-roll them again.
  A fourth to look at each time is `tauri-utils` to `toml` 1.1.2 (Tauri's config
  and ACL files): cargo picked it itself on 2026-12-26, but 0.9.12 is in the
  lock too and fits as well. Two of 2026-10-30's binds are gone: the old targets
  of `num_enum_derive` (`proc-macro-crate`) and `data-encoding-macro-internal`
  (`syn` 1) left the lock with Tauri 2.13. `generator`, `iana-time-zone` and
  `wmi`, hand-rebound on 2026-10-12, moved to 0.62 with #791 because their old
  targets left the lock. That tripwire
  reads the root `Cargo.lock` only. `ee/`'s lock has none of the
  `windows` / `windows-core` / `wmi` crates behind #187; it does carry
  `windows-sys`, whose edges can re-roll, but nothing builds `ee/` for
  Windows, so a re-rolled one is inert. Auto-MERGE stays off everywhere by
  posture — a lockfile diff gets human eyes. House rule: every `deny.toml`
  `[advisories]` ignore carries a written reason + revisit trigger — zero
  unexplained entries. The 2026-08-07 backlog disposition cleared three
  advisories by lockfile-only updates and masked seven; the 2026-08-07
  `[graph].all-features` widening and gortyn/3.1 brought the set to 21.
  **A mask is a pre-release loan, not a disposition: before a tagged
  release, re-run the disposition and clear the set — any mask that
  survives needs an explicit per-entry accepted-risk decision, never a
  silent carry** (the cut-gated twin of this item is
  `docs/prds/v1.0/pre-1.0-release-readiness.md` §2 item 7).

  **Package age (operator ruling 2026-10-21): 3 days in every ecosystem.**
  A resolve picks the newest release a range admits, so a hijacked release
  can land in a lock within minutes of its publication; a minimum age gives
  a hijack that long to be noticed first. bun: `app/bunfig.toml`
  `minimumReleaseAge = 259200` gates every resolve, including the lane's
  `bun audit fix`, which still applies the advisory's own fixed release.
  The setting never rejects a lockfile, so the lane's verify job also
  runs `scripts/advisories/bun-lock-age.ts` before offering it: every
  entry the fix adds must be at least 3 days old by the registry's publish
  time, except each fixed package's lowest safe release exactly, as the
  job's own `bun audit fix --dry-run` plans it over the base lock (a run
  asserts the dry-run wrote and installed nothing). It also holds every
  changed entry's dependency lists and integrity to the registry's, and the
  closure guard refuses an entry whose key names a different package than
  its id: the guard grows the closure from the new lock's own lists, so a
  forged list or a swapped key would otherwise pass (found by the PR's
  adversarial read, operator ruling 2026-10-21). A
  person's `bun.lock` change gets the same check on every PR: CI's `app`
  job runs `scripts/check-bun-lock-age.sh` before the install, with the
  same exemption, recomputed (`owed/release-readiness/t9/15`, fixed).
  Cargo: CI's `license` job runs `scripts/check-cargo-lock-age.sh` on every
  PR. Any crates.io package the PR adds to a checked-in `Cargo.lock` must be
  at least 3 days old by crates.io's `created_at`, or be listed as an
  advisory's fixed release in `.github/cargo-lock-age-exceptions.txt`
  (`name@version RUSTSEC-…|GHSA-…`). So a Dependabot or hand-made security
  update younger than that needs one human-added line per new release.
  Replayed on #712, the 10-21 eMudhra fix: three releases 43–56 h old were
  refused until listed. The check fails closed on a missing crates.io
  answer. Cargo's own `global-min-publish-age` waits for the 1.100
  toolchain (`owed/release-readiness/t9/11`), and even then gates only a
  local resolve. CI's cargo-deny installs are version-pinned.
  GitHub Actions and the guest images are pinned by hash, with no age check
  on a new pin (`owed/release-readiness/t9/12`). Dependabot's `cooldown` is
  version-updates only, and those are off (`owed/release-readiness/t9/13`).

  **Re-disposition, 2026-10-12 (release-readiness T9), as built.** Measured
  with cargo-deny 0.19.8 against advisory-db `57dcc0f2`; root and `ee/`.
  `ee/` had no ignore list and no finding then. Of the root's 21 masks, ten
  were DROPPED (upstream withdrew the gtk-rs GTK3 advisories,
  `withdrawn = "2026-08-14"`, advisory-db commit `b266fb89`, after the
  gtk-rs repository was unarchived; gtk 0.18.2 stayed locked until
  2026-12-26, when Tauri 2.13.1 took gtk 0.19 and dropped
  `proc-macro-error`: #1114, the RUSTSEC-2024-0370 row below), seven
  were FIXED by in-req lockfile updates, and four survive as **accepted**
  risks, one row each below (a fifth, RUSTSEC-2026-0387, was ruled on
  2026-11-04: its own row, #807; three more on 2026-12-15, the last
  three rows). The fixes: `wayland-scanner`
  0.31.7 → 0.31.11 drops quick-xml 0.37.5 (RUSTSEC-2026-0194/0195), and,
  on the operator's ruling (2026-10-12: fix, not accept), `tauri-utils`
  2.9.2 → 2.10.1 drops urlpattern 0.3 and the five rust-unic crates
  (RUSTSEC-2025-{0075,0080,0081,0098,0100}). The four accepted masks'
  `deny.toml` reasons keep the advisory, its route, at most a one-clause exposure and the revisit
  trigger, and point here for the evidence; change a reason together with
  its row. The operator ruled every row on 2026-10-12 (the **Ruling**
  column). Three earlier reasons stated wrong facts and
  were corrected: `paste` also enters through iroh, so the youki bump does
  not clear it; rust-unic was a RUNTIME dependency of the app, not
  build-only; and `proc-macro-error` enters through `glib-macros` and
  `gtk3-macros`. Each fix path is costed in
  [`future/0244`](future/0244-pre-release-dependency-refresh.md), and the
  lockfiles no lane scans are listed with the reasons in
  `.github/dependabot.yml`.
  The advisories lane was off from 2026-10-01 to 2026-10-12 (workflow
  state `disabled_manually`; nothing recorded why). The operator re-enabled
  it on 2026-10-12 (T9 Q5; state `active`). Its stale-mask warning, which
  this posture relies on, fires only when it runs. Nothing alerts while the
  lane is disabled: its only alarm is the failure email a run sends, so its
  liveness is unchecked until the supply-chain gates are finalized
  (operator ruling 2026-10-12).
  The operator disabled it again on 2026-10-21: its autofix job still held
  the App write token, persisted by checkout, while it ran freshly resolved
  npm code. Re-enabling it is the operator's, after the report-only
  design above merges and its drill passes.

  | ID | Crate | How it enters (`cargo tree -i <crate> --all-features --target all -e normal,build`) | Lands in | Exposure, and the check behind it | Fix path | Revisit | Ruling |
  |---|---|---|---|---|---|---|---|
  | RUSTSEC-2024-0437 (vulnerability) | protobuf 3.2.0 | was `libcontainer =0.6.0` (direct, and via `rust-criu 0.4.0`) ← `proxenos-sandbox` | — (no longer in the graph) | — | **FIXED**: `libcontainer =0.7.0` (`rust-criu 0.6.1` → protobuf 3.7.2, the patched release); mask removed | — | accepted, operator 2026-10-12; fixed by the bump, 2026-12-23 (`owed/release-readiness/t7/03`) |
  | RUSTSEC-2024-0436 (unmaintained) | paste 1.0.15 | `netlink-packet-core 0.8.1` ← `libcontainer =0.7.0` (direct, and via `netlink-packet-route 0.31.0`); iroh's `netwatch 0.20.3` is on 0.9.0 | proc-macro: compile time only; Linux graph | No vulnerability; nothing of paste reaches a binary | `libcontainer` 0.8.0 or later, which takes netlink-packet-core 0.9.0, without paste | the next youki bump (0244) | accepted, operator 2026-10-12 |
  | RUSTSEC-2025-0075, -0080, -0081, -0098, -0100 (unmaintained) | unic-char-range, unic-common, unic-char-property, unic-ucd-version, unic-ucd-ident 0.9.0 | was `urlpattern 0.3.0` ← `tauri-utils 2.9.2` | — (no longer in the graph) | — | **FIXED**: `cargo update -p tauri-utils` → 2.10.1 (urlpattern ^0.6); masks removed | — | operator 2026-10-12: fix, not accept |
  | RUSTSEC-2024-0370 (unmaintained) | proc-macro-error 1.0.4 | was `glib-macros 0.18.5` and `gtk3-macros 0.18.2` ← gtk-rs 0.18 ← wry/tauri | — (no longer in the graph) | — | **FIXED**: `tauri` 2.13.1 (wry 0.58, gtk 0.19, glib 0.22), which also drops `glib` 0.18.5 (RUSTSEC-2024-0429); mask removed | — | accepted, operator 2026-10-12; fixed by the update, 2026-12-26 (rr-operator-msrv-192-1) |
  | RUSTSEC-2023-0071 (vulnerability) | rsa 0.9.10 | `ssh-key 0.6.7` (`rsa` feature) ← `proxenos-ssh-agent-broker` ← `proxenos-kernel`; also the broker's fuzz lock | proxd, every platform | Marvin is a timing channel in private-key operations. The broker only verifies (`hostkey.rs` `verify`); its `generators` feature (dev and fuzz only; `proxenos-kernel` takes the broker without it) makes Ed25519/ECDSA keys only; no RSA private key exists in proxd | `rsa` 0.10.0, through `ssh-key` 0.7.0, whose `rsa` feature requires it (advisory-db `c5d0516f`, 2026-12-19, `patched = [">= 0.10.0"]`; crates.io's index lists both as stable and not yanked, read 2026-12-19). The root, `ee/` and `spikes/iroh-mesh` lockfiles also hold `rsa` 0.9.10 through `sqlx-mysql` 0.8.6, which none of them builds (`cargo tree -i rsa` with the flags in this table's header, run on each 2026-12-19, shows no such route); that entry goes with `sqlx` 0.9, which needs Rust 1.94 (our MSRV is 1.92) | the move to `ssh-key` 0.7, and to `sqlx` 0.9 for the lockfiles (0244) | accepted, operator 2026-10-12; confirmed 2026-12-19 with the patched release known |
  | RUSTSEC-2026-0387 (vulnerability) | crypto-bigint 0.5.5 | `ssh-key 0.6.7` (`p256`, `p384`, `p521` features) → `p256 0.13.2` / `p384 0.13.1` / `p521 0.13.3` → `elliptic-curve 0.13.8` ← `proxenos-ssh-agent-broker` ← `proxenos-kernel`; also the broker's fuzz lock | proxd, every platform | Timing variability in arithmetic meant to be constant-time; it matters only on secret scalars. The broker only parses host keys and verifies (`hostkey.rs` `verify`, ECDSA through ssh-key's `Verifier`); its `generators` feature (dev and fuzz only) is the one path that makes and signs keys on 0.13. Every shipped secret-key site (entitlementd's voucher issuer and App Store Connect keys) moved to the 0.14 curves (`crypto-bigint` 0.7.10) on 2026-11-04 (`cargo tree -i crypto-bigint@0.5.5 --all-features --target all -e normal,build`: the ssh-key route only) | `ssh-key` 0.7 stable; dropping ssh-key's curve features instead breaks ECDSA host-key verify at runtime (30 of 154 broker tests) unless the broker gains its own ECDSA decoder (measured 2026-11-04, t9/30) | ssh-key 0.7 stable (owed/release-readiness/t9/30): 0.7.0 is out, and the upgrade is `future/0244`'s; the ignore and its `[bans]` guards (root: the 0.13 stack allowed only under ssh-key; `ee/`: banned outright; both enforced by CI's `cargo deny check ... bans`) are removed together | accepted, operator 2026-11-04 (over the decoder), with the route guard (#807) |
  | RUSTSEC-2026-0620 (vulnerability) | curve25519-dalek 4.1.3 | `ed25519-dalek 2.2.0` ← `proxenos-mesh-cert`, `proxenos-ssh-agent-broker` | proxd, `proxenos-test-client`, the coordinator (`proxenos-agora`) and the desktop app on every platform; entitlementd (`ee/`); the iOS app (`ios/mesh-cert-ffi`) | Wrong results from scalar multiplication on the AVX-512 backend. In 4.1.3 that backend sits behind `cfg(nightly)`, which its `build.rs` sets only for a nightly rustc. Proxenos builds on pinned stable (`rust-toolchain.toml`, 1.98.0), so no shipped binary holds it. The backend is x86_64 code, and both targets of the iOS library are arm64. `scripts/fuzz.sh` does build `proxenos-mesh-cert` on nightly: test only | 5.1.0; 4.x has no fix, and `ed25519-dalek 2.2.0` requires `curve25519-dalek ^4`. iroh's 5.0.0-rc.0 copy moved to 5.1.0 on 2026-12-16 | the move to ed25519-dalek 3 (owed/release-readiness/t9/142); the ignores (root, `ee/`, `ios/mesh-cert-ffi`) and the `[bans]` guards on 5.x below 5.1.0 (root and `ee/`) go together | accepted and tracked, operator 2026-12-15 |
  | RUSTSEC-2026-0459 (vulnerability) | libsqlite3-sys 0.30.1 (bundled SQLite) | `sqlx-sqlite 0.8.6` ← `sqlx 0.8.6` ← `proxenos-store` and the crates over it | proxd, `proxenos-test-client`, `proxenos-ssh` and the desktop app on every platform; entitlementd (`ee/`) | Uninitialized memory is returned when a database is opened beside a `-wal` file of another page size, so it needs a pair a less trusted party wrote. proxd opens one database, `state.db` in its state dir (`proxenos-store/src/lib.rs`, the only non-test `SqliteConnectOptions` in `crates/` and `app/`): mode 0700 on Unix, owner and ACL judged on Windows. entitlementd opens only its own store (`store.rs` `open`). An owner who binds the state dir writable into a sandbox hands it that pair; create WARNs on it | libsqlite3-sys 0.39.0, through sqlx 0.9.1 or later (0.9.0 stops below 0.38), which needs Rust 1.94 (our MSRV is 1.92) | an MSRV of 1.94 and sqlx 0.9.1 or later (owed/release-readiness/t9/143) | accepted and tracked, operator 2026-12-15 (proxd) and 2026-12-16 (entitlementd) |
  | RUSTSEC-2026-0543 (unmaintained) | chrono 0.4.44 | Linux: `libcontainer =0.7.0` and its `procfs 0.18.0`; Windows: iroh's `netwatch 0.20.3` and its `wmi 0.18.4` | Linux: proxd, `proxenos-test-client` and the desktop app; Windows: proxd and the coordinator (`proxenos-agora`); nothing on macOS | No vulnerability. No workspace crate uses chrono itself | none today: no safe upgrade, and libcontainer 0.9.0 and netwatch 0.20.3, the newest on 2026-12-23, both still require it | those four crates leaving chrono | accepted, revisit, operator 2026-12-15 |
- **Entitlement deployment rings: decide the pre-release / beta story before
  the granting lever gets automated.** Today there is one entitlement
  deployment, one house `comp` row, and no pipeline, so nothing is wrong. Going
  public changes all three at once: a public repo implies a real
  test->promote->deploy pipeline across the entitlementd node(s) and the
  relays, and it is also when a TestFlight ring becomes worth having. The
  obvious shortcut for either — `comp add` from CI — hands automation a
  credential granting entitlement to arbitrary roots, reintroducing as "CI has
  SSH" precisely the admin surface ADR 0028 declined for the granting
  mechanism. The model, and why it needs no new surface, is
  [`future/0057`](future/0057-entitlement-deployment-rings.md): a **ring** is
  `{issuer keypair, entitlementd, relay set, app build}`, and rings separate
  STRUCTURALLY — a ring's voucher cannot verify on another ring's relays
  (they never pinned that issuer) and its rows cannot redeem on another ring's
  service (byzantion/10's P6 environment scoping). CI fixtures ride a ring's
  issuer with no store rows; TestFlight testers ride it with real ones, which
  is the part worth wanting: they exercise `/v1/subscribe`, the JWS chain
  verification, the notification fold and the rebind bookkeeping continuously,
  which the house comp row structurally cannot, and TestFlight IAP is Sandbox
  so it costs nothing and renews in ~5 minutes. Four things must be settled
  together before the first automated deploy or beta build, and the ordering
  matters: (1) land the audit's **P15 pin validation first** — automating relay
  config while a malformed `issuer_pubs` pin denies every voucher fleet-wide
  behind a successful-looking startup log is automating a silent outage;
  (2) mint the pre-release issuer and pin it on pre-release relays ONLY —
  production must never be told the key; (3) decide the **bundle id**, and note
  the wrong choice is silent: the SAME bundle id means a TestFlight install
  replaces the App Store build, inherits its keychain, and moves a tester's
  PRODUCTION mesh root onto the pre-release ring (recommended: distinct, which
  also lands next to `future/0041`'s open "one phone app or two"); (4) give the
  app **two builds, never a runtime toggle** — `assert-bounded-egress.sh` check
  4 pins one immutable origin constant for good reason, and teaching it about
  per-configuration constants is the exact change class that produced audit
  finding P23, so any edit there must prove the check still FAILS on an
  injected violation. Also open and cheaper to settle now: the house fleet's
  grant is open-ended (`CompUntil::Never`), the one comp row that opts out of
  the time-boxing ADR 0028 cites when justifying the rail, and `comp list` is
  the sole visibility surface — a manual CLI invocation with no startup log and
  no periodic assertion behind it. Finally, the App-Manager-role App Store
  Connect API key used through phase-10 development was **revoked on
  2026-11-12**. The DSA trader declaration (recorded outstanding at 10.5b) is
  due at the App Store release (release-readiness T12), not at go-public.

- **A refund BEFORE the first bind still creates an `active` subscription —
  FIXED IN CODE 2026-08-07; the LIVE arm is still a go-live gate.**
  *(2026-12-27: the gate is the first sale of relay access, not an App Store
  release before it. Two proofs come before customers get the offer: the
  sandbox rehearsal below (release-readiness BETA-3 says what counts if the
  sandbox cannot refund), and one real purchase (T12). ADR 0028 decision 21 has
  the order. Accepted risk for a release that ships before customers get the
  offer (REL-1): this entry may stay open, because without a product on sale no
  customer has a real purchase to refund.)* Found by
  the automated review on PR #168 (`54bd3fc`), confirmed link-by-link against
  the tree. Fixed as decided below (option 1, failing closed); the as-built,
  and what has NOT been proven live, are at the end of this entry. Left in
  place rather than deleted because the ASC-key coupling it introduces is a
  live go-public concern, and because the chain is worth not re-deriving.
  `Repo::bind_app_store_transaction`'s first-bind (`None`) arm inserts
  `status = 'active'` unconditionally from the presented artifact; every
  liveness guard — the `stale` ordering check and the prior-status check —
  lives only in the `Some(row)` rebind arm, where it compares against a prior
  row. **Distinct from the audit's P3** (refund-then-*rebind*, fixed): with no
  row bound, P3's guards are structurally inapplicable. The chain: refund
  before ever calling `/v1/subscribe` → the lone `REFUND` notification hits
  `fold.rs`'s Rule 1 ("the rail never creates"), is dropped as
  `unknown_transaction` with a 200, and Apple never resends (V2 retries only on
  non-2xx) → later `/v1/subscribe` with the cached **pre-refund** JWS passes
  `subscribe.rs`'s refund gate, which reads the artifact's claim rather than
  Apple's current state, and `verify_apple_jws` is network-free (validity
  checked at the artifact's own `signedDate`, no age bound anywhere) → an
  `active` row mints paid vouchers for a refunded purchase for up to a full
  period, with no server signal that corrects it. **Unreachable today** — the
  only live rail is Apple's SANDBOX environment against the rehearsal app and
  there are no external customers — which is why it is a go-live gate rather
  than a phase-10 close blocker. Two candidate fixes, each a hypothesis until
  executed: (1) a live App Store Server `subscription_status` lookup on the
  first-bind path (authoritative; the client exists but is CLI-only), or (2) an
  artifact-age bound on `signedDate` (cheap and network-free, but the window
  must be MEASURED against real purchase→bind latency, not guessed, or
  legitimate first binds are refused). Whichever ships needs a discriminating
  repro that FAILS on today's code, in the pattern the phase-10 audit's
  refuters established.

  **Operator lean, recorded 2026-08-07: fix (1), FAILING CLOSED** — with the
  blast radius traced against the code rather than assumed. The Apple call
  would sit on `/v1/subscribe`'s first-bind arm, which is the rarest call in
  the system (once per mesh per subscription); **no path a paying customer
  touches goes near Apple.** `POST /v1/voucher` — the daily hot path on every
  seat — resolves through `root_status`, a pure SQLite read; notification folds
  are push-driven and make no outbound call; relay admission never contacts
  entitlementd at all (agora verifies a signature against the pinned issuer).
  So an Apple outage degrades exactly one thing: NEW first binds. That
  customer gets a typed refusal, retries when Apple returns, and loses nothing
  — Apple holds the transaction, the JWS is durable client-side, no row was
  created, and a retry needs only a fresh nonce. The asymmetry is the
  argument: fail-closed is loud, attended, and self-correcting, while
  fail-open is silent and permanently uncorrected (Apple never resends the
  dropped REFUND, so nothing downstream ever notices the bad row).

  Three traps for whoever implements it. **Do not stack (1) and (2) naively** —
  a long outage could push a legitimate JWS past an age window and make a real
  purchase permanently unbindable; pick one, or clock the age from first
  presentation rather than `signedDate`. **Fail-closed promotes the ASC API key
  to an availability dependency**, not merely an integrity one: an expired or
  badly-rotated key silently becomes "no new customer can subscribe", which
  couples this to every rotation of that key and argues for a startup
  assertion plus alerting on that call's error rate. And **the lookup must
  follow the artifact's own `environment`** — the App Store Server API has
  separate sandbox and production hosts, so a fixed host makes every sandbox
  rehearsal bind fail closed against production.

  **As built (2026-08-07).** The guard lands in
  `bind_app_store_transaction`'s `None` arm itself, not in the caller: the
  store answers a create attempt with `BindError::FirstBindNeedsRailConfirmation`
  unless handed `FirstBindLiveness::Confirmed`, and `/v1/subscribe` responds by
  consulting the rail and calling again. That placement IS the finding's
  lesson — the caller cannot know it is a create until the store's SELECT says
  so, and a second copy of the existence predicate in the handler is the drift
  the P3 commit warned about. The rail call sits deliberately OUTSIDE the store
  transaction: `bind_app_store_transaction` opens `BEGIN IMMEDIATE` (the
  audit's P29 fix), so threading a lookup into it would hold SQLite's write
  lock across a call to Apple. `appstore/liveness.rs` splits transport
  (`RailStatusSource`, whose second implementer is the tests' scripted rail)
  from the decision (`confirm_live`, pure and table-driven), and the decision
  reads only fields inside the JWS Apple signed — the unsigned numeric `status`
  in the response envelope is exactly the trust shortcut the client's module
  docs refuse, so `revocationDate` is what decides. Two refusals, both closed:
  403 `subscription_not_live` and 503 + `Retry-After` `rail_unavailable`.

  The three traps, as resolved. **(1) No age bound was added** — the live
  lookup replaces it, so nothing can make a legitimate purchase permanently
  unbindable. **(2) The ASC key** became `serve` configuration
  (`PROXENOS_ENTITLEMENT_ASC_{KEY_ID,ISSUER_ID,KEY_FILE}`), custody-checked and
  parsed at startup — a missing or group-readable key refuses to START rather
  than refusing every new customer later — plus a DETACHED probe that asks
  Apple once and logs `event="asc_key_rejected"` at ERROR, which is the line to
  alert on. Detached on purpose: a blocking probe would hand the whole service
  the Apple dependency this design exists to keep off `/v1/voucher`.
  **(3) The environment trap dissolved structurally**: `AppStorePolicy::admits`
  already enforces strict environment equality at gate 4, BEFORE the bind, so
  by lookup time the artifact's environment IS the deployment's, and one
  `Environment` value builds both the policy and the client — the host reached
  and the environment enforced cannot diverge.

  **Deploy ordering, load-bearing:** `compose.yaml` set only
  `PROXENOS_ENTITLEMENT_ASC_KEY_FILE`. With the App Store rail configured,
  `serve` now refuses to start without the key id and issuer id too, so the two
  new variables must land WITH the binary rather than after it.

  Pinned by `a_refund_before_the_first_bind_cannot_create_a_subscription` (the
  repro, written first and observed failing `left: 200, right: 403` against the
  pre-fix tree),
  `an_unreachable_rail_refuses_a_first_bind_and_leaves_the_fleet_minting` (the
  blast-radius claim as a test: an already-bound seat still mints 200 through
  the same outage), `only_a_first_bind_consults_the_rail`,
  `the_rail_answer_is_re_checked_against_this_deployments_claims`,
  `a_live_subscription_still_binds_on_its_first_presentation`, and
  `a_first_bind_without_rail_confirmation_is_refused` at the store layer — all
  six re-run with the guard spliced back out, all six observed failing.

  **What is NOT proven, named rather than implied.** Everything above is
  hermetic plus one live sentinel probe. The refund-before-first-bind sequence
  has never been driven against real Apple: buy in sandbox, refund BEFORE any
  `/v1/subscribe`, then present the archived artifact and watch the service
  answer 403 `subscription_not_live`. **That rehearsal is the gate on the first
  real purchase, and it is deliberately deferred to the developer-account swap**
  (throwaway `<rehearsal-bundle-id>` → the Proxenos Systems
  account and the real identifiers). Running it now against the throwaway
  account would prove a ring that is about to be discarded — `future/0057`'s
  point exactly, since a ring is `{issuer keypair, entitlementd, relay set, app
  build}` and the swap replaces three of the four — so it would have to be run
  again anyway. Deferring costs nothing while there are no external customers
  and the code is already in.

  Two things that must NOT wait for that swap:
  1. **Set `PROXENOS_ENTITLEMENT_ASC_KEY_ID` and `_ASC_ISSUER_ID` on the
     entitlementd box now**, ahead of the binary. They are inert to the old
     binary's `serve` and they remove a boot trap: any routine roll that picks
     up the new binary without them exits at startup.
  2. **Nothing else** — the fix is safe to sit unmerged-to-prod. The exploit
     needs a real non-sandbox purchase, which needs the App Store release,
     which is behind this same gate.

  When the swap happens it also discharges neighbours cheaply: the real bundle
  id is already what the tree commits (`systems.proxenos.Root`), so the
  local uncommitted `defaultBaseURL` / bundle-id edits stop existing.
  One convenience the fix creates for
  the rehearsal, worth recording: an unreachable service now leaves the
  transaction unfinished by design, which IS the "purchased but never bound"
  precondition — buy with the box stopped, refund, start the box, relaunch.
  (Whether Apple's sandbox can be made to issue the refund at all is the one
  step nobody here has executed; find that out before scheduling the arm.)

- **Pre-public hygiene: action pinning, the bundle SBOM, the operator CLI's
  name, and one Landlock comment (recorded 2026-09-28).** Four small items
  from the security review that filed `future/0158`–`0161`. None needs design
  work.
  1. **SHA-pin the GitHub Actions — DONE (release-readiness T9a,
     2026-10-11).** A tag can move, so every `uses:` under `.github/` is
     now pinned to a 40-hex commit with its tag kept as a `# vN` comment.
     The pass pinned the 67 of 139 that named a tag, each to the commit its
     tag named on 2026-10-11 (annotated tags peeled); the 72 existing pins
     were left as they were. `scripts/check-action-pins.py` refuses an
     unpinned one, with no exemption. It reads each file twice and the two
     readings must agree on which lines hold a `uses` key. A YAML parse
     (PyYAML) catches every spelling the runner honours (explicit key,
     anchor, tag, escape) and refuses one whose value is not a SHA. A line
     scan, the only reading that sees the `# vN` comment, refuses any other
     shape. A local action must sit under `./.github/`, where the check
     reads it. A remote ref to this repository, a symlink there, and a
     `.YML`-style extension (a case-insensitive runner still finds it) are
     refused. CI runs its `--test`
     fixtures, then the tree, in the `agent-hooks` job. PyYAML is the
     check's one dependency: the step installs `python3-yaml` only when the
     runner's system `python3` lacks it. Consequences of the pins:
     - **Pins only move by hand.** No automation bumps them for freshness,
       and there is no cadence (operator ruling, T9b, 2026-10-12).
       Dependabot's `github-actions` entry turns an advisory against a
       pinned action into a grouped security PR, which is the one
       automated path. It ignores `anthropics/claude-code-action`. A bump to
       `anthropics/claude-code-action` in `claude-code-review.yml` must
       first pass `tools/review/probe-permissions.py` (the Claude Code PR
       review item above). The probe does not show where the findings are, so
       the first `/review` after the bump is read before others are asked for:
       it must say "Coverage certified" and hold a findings list the Report step
       could read, an empty one included. #944's bump moved the findings out of
       the final message, and the reviews stayed green without them
       (`owed/release-readiness/t9/159`).
     - **One action has three pins.** `taiki-e/install-action` is at
       `b1bff72f` (v2.90.19) in the four steps that install protoc on a hosted
       Windows runner, moved there on 2026-12-16 because that image no longer
       has `unzip` on its PATH. The other lanes this pass pinned stay at
       `ab689535`, and the older pin `a2a5f6e9` is unchanged.
     - **The pin freezes the tools that action installs.** The action
       carries its own tool manifest, so each pin also freezes the
       `cargo-nextest`, `protoc` and `cargo-deny` versions it installs.
       Those tools stay at the pinned manifest's versions until the pin is
       bumped.
  2. **Install `cargo-sbom` in the bundle jobs — DONE (release-readiness
     T9b, 2026-10-12).** A `bundle-sbom` job in each of ci.yml,
     branch-bundles.yml and release.yml installs cargo-sbom 0.10.0
     (`cargo install --locked`) and uploads the raw document. That job holds
     `contents: read` only. Every producer (ci.yml ×3, branch-bundles.yml ×3,
     release.yml ×1) downloads the document and packages with
     `PROXENOS_REQUIRE_SPDX_SBOM=1 … --sbom <file>`. Under that flag the script
     refuses both the lockfile fallback and running cargo-sbom itself. The split
     is an operator ruling (2026-10-12): `cargo install` builds and runs a
     crates.io tree outside the workspace's locked, cargo-deny'd graph, and a
     compromised crate there could sign provenance as this repository. What
     holds now, and only this: no cargo tool outside Cargo.lock is installed
     or run in any job holding `id-token: write`, in all three workflows, and
     `ci-gate-table.py` refuses `cargo install`/`cargo sbom`/binstall there.
     ci.yml's three attesting jobs still run other third-party code with the
     token, unchanged by this item: `cargo build` of the Cargo.lock graph (its
     build scripts; the attested artifact), unpinned system packages (apt on
     Linux, brew on macOS, choco on Windows when zstd is absent), `rustup`, and
     the Linux job's Firecracker fetch. Splitting build from attest there is
     [future/0226](future/0226-attesting-jobs-also-build-what-they-attest.md).
     In release.yml they are split (2026-12-23): `appimage-linux` builds without
     the token, and `attest-proxd` attests and builds nothing.
     cargo-sbom reads unfiltered `cargo metadata`, so one document per commit
     covers all three platforms. `scripts/check-bundle-sbom.sh` then
     reads the archive: the manifest must say `spdx-2.3` and
     `sbom.spdx.json` must say `SPDX-2.3`. `ci-gate-table.py` holds all seven
     producers to that. cargo-sbom's raw output differed on every run (a
     random-UUID namespace, the wall clock, hash-ordered arrays), so the
     script normalizes it with jq, and two pinned-epoch runs of one commit
     still give one sha256. The document covers the whole workspace, a
     superset of the staged binaries (operator ruling). Local packaging keeps
     the fallback. Producers run on main only (on a `workflow_dispatch` since
     2026-10-14), so the first real SPDX bundle is observed after merge. The original item, for the record:
     `scripts/package-proxd-bundle.sh:168-183` writes an SPDX SBOM only when
     `cargo-sbom` is on `PATH`, and falls back to shipping `Cargo.lock`
     otherwise. No workflow installs it, so every CI bundle's "SBOM" today is
     the lockfile.
  3. **Give the operator CLI a product name.** The binary operators use is
     `proxenos-test-client`. Before a public build, ship it under a
     product name, and keep the old name as an alias for one minor.
  4. **Correct the `PartiallyEnforced` comment in `fc_shares.rs` — RESOLVED
     (2026-12-15).** The comment now names each dropped right and which way
     it cuts. The original item, for the record:
     `crates/proxenos-sandbox/src/backend/fc_shares.rs:404-407` said the
     rights best-effort drops on an older kernel "make the domain MORE
     restrictive, never less".
     - That is true for `REFER`, because a v1 domain always denies
       reparenting.
     - It is not true for `TRUNCATE` (ABI v3) or `IOCTL_DEV` (ABI v5). On a
       kernel that does not know those rights, the operations they govern go
       unrestricted.
     - The v1 floor is a deliberate decision, and the behaviour stays. The
       comment should state the trade-off accurately.
- **Raw evidence captures: offload after go-public (decided 2026-12-07)**. Tier 3 of
  `tools/evidence/README.md` "Evidence tiers" (screenshots, recordings, raw
  dumps; about 86 MB of `docs/prds/*/results/transcripts/` on 2026-12-07) stays
  in the tree and in history through the public flip; from 2026-12-07 new
  screenshots, recordings and sensitive captures are archived privately and
  pinned by digest (`derivation.raw_archive`). At the first track after
  go-public:
  1. **Public destination: content-addressed bundles plus a private archive.**
     Sanitized captures go out as `.tar.zst` bundles (GitHub Releases or an
     object store), each named in its record by the manifest digest
     `archive-hash` prints and an `https://` `uri`; unscrubbed screenshots,
     live fleet telemetry and store or account ceremonies stay private
     (`visibility: "private"`). Not a sibling evidence repository: it would hold
     the binaries in git for good and need its own license, CI and scrub lane.
     Packing the bundle is the build left for then; hashing and verifying exist.
  2. **Clearing the working tree of historical captures is a separate decision**
     taken then. No file that `panoptest.toml`'s `gate.evidence` validators
     (`m23-evidence` … `m46-evidence`) or `tools/gortyn-m*` read moves until those
     validators are updated or retired by an operator ruling. History is never
     rewritten (provenance timestamps, above).
- **Linux bundles carry the Firecracker guest and VMM (recorded
  2026-10-01).** CI's `guest-image-firecracker` job builds the guest from the
  same commit, and every Linux proxd bundle embeds it; so does the release
  AppImage's proxd. A bundle-installed seat can then offer the micro-VM tier
  the way macOS and Windows seats offer theirs. Status of the gaps:
  1. **The `firecracker` VMM — RESOLVED (2026-10-01).** It had been a host
     prerequisite: ADR 0023 decision 7 left bundling to release engineering.
     The operator ruled it in, and the decision now carries an as-built note.
     - What ships: the bundles and the AppImage carry upstream's x86_64
       binary (v1.16.2 at first, v1.19.0 since 2026-12-23) beside `proxd`,
       with its LICENSE, NOTICE and THIRD-PARTY.
       `assets/firecracker-vmm/fetch.sh` fetches it against sha256 pins. The
       jailer is not shipped.
     - How it is found: env ▸ config.toml ▸ beside the executable ▸ `PATH`,
       in the daemon and the doctor alike.
     - What the seat still provides: read-write `/dev/kvm` only, which is the
       host's own posture.
  2. **The rootdisk was not byte-reproducible on Odin**
     ([future/0183](future/0183-the-firecracker-rootdisk-differs-on-every-build.md),
     Resolved 2026-10-18). Two builds of one tree on Odin (2026-10-01) gave
     the same `vmlinux` (`d3ecb779…`, the doc baseline) and different
     `rootdisk.ext4` bytes, and a per-file diff blamed the entrypoint. As
     measured by release-readiness/T9 (2026-10-17): the entrypoint is
     identical build to build on Odin today (`ce5b2a86…` in two hand builds
     and four images; the 2026-10-01 difference did not reproduce and has no
     attributed cause). The variance was `mkfs.ext4 -d` copying the
     builder container's SELinux label, with its per-run random MCS
     categories, into every inode — invisible to `diff -rq`. `-E
     no_copy_xattrs` fixes it (two builds then identical; the Windows guest
     shares the recipe and the fix). Hosted CI never had it: no SELinux,
     and the `guest-image-firecracker` job printed one archive sha
     (`d869c867…`) in all six runs of three commits (2026-10-16,
     07:08–10:11 UTC). What moves a CI guest's sha, so a seat's re-unpack:
     an image input; and, inferred rather than measured CI against CI, the
     trixie mirror between two CI builds (curl and libexpat differ between
     the 2026-10-07 CI build and a 2026-10-17 Odin build, a cross-host
     pair). A change in the hosted runner's own tools (`tar`, `zstd`,
     podman) is unmeasured (`owed/release-readiness/t9/03`). What a release publishes for
     rebuilding the Firecracker guest names Docker and
     `scripts/rebuild-guest-image.sh` since #1136; until then the draft's text
     named podman (PR #1060).
     This is the Firecracker half of the
     open byte-honesty question in the `release.yml` item above.
  3. **Size.** The guest adds ~115 MB to the Linux bundle, because the
     archive is already `zstd -19` and the bundle's own compression gains
     nothing on it. The VMM adds ~1.2 MB. The AppImage download grows the same
     way. Measured on Odin, the bundle grew 124.0 MB → 239.3 MB with the guest
     → 240.6 MB with the VMM. Fetching the guest on first use instead would
     be a design change.

- **Cited proofs pending re-check** (`owed/release-readiness/t9/131`): a census
  found at least 177 places where a closed doc cites a test as proof and the
  test changed after the doc closed (or after its citation, where the doc's
  close date could not be found), with no accepted `Re-verified:` trailer since
  (9 carry one the census refused in form). Until t9/131 re-splices them, those
  citations are pending: the doc names the test, but whether it still fails when
  what it guards breaks is not known. The list, and how it was made:
  `docs/prds/release-readiness/results/t9-75-census/`.
