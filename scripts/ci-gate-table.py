#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Execute ci.yml's actual ci-gate verdict and preflight steps against fixtures.

The verdict runs under bash with the real jq, fed the `toJSON(needs)` shape
GitHub supplies. Preflight's decision runs in a real throwaway git repository
(merges whose trees do and do not equal the PR head) with a fake `gh` that
serves the Actions API responses and logs every call; it never contacts
GitHub. The expectations below are this file's own statement of the rule,
never read back from the workflow, so an edit to either side shows up as a
failed row. Structural assertions pin what the rows cannot reach: the needs
list is every job except the producers, those producers stay gated to a
dispatch on main and independent of preflight, and the job guards,
permissions and cache settings the verdict relies on.
"""
import difflib
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import textwrap

WORKFLOW = Path(".github/workflows/ci.yml")
# Dispatch-on-main only and slow (60-90 min). verify-close.sh judges the three
# proxd-artifact jobs on the close commit's workflow_dispatch run; the others feed
# them, so a failure there shows as a missing bundle. Not guest-image-macos-again:
# it only compares, and no bundle or close waits for it.
PRODUCERS = {"proxd-artifact-linux", "proxd-artifact-macos", "proxd-artifact-windows", "bundle-sbom",
             "guest-image-macos", "guest-image-macos-again", "guest-image-windows"}
# Run on every push to main (Q8: they refresh main's caches; linux-app-build's
# push run is also the optimized AppImage build, PRs building it unoptimized),
# so they must succeed even when preflight skips a post-merge push.
PUSH_LANES = ("app", "license", "ee", "linux-app-check", "linux-app-build")
# The Firecracker guest is mandatory there too: its push run saves main's
# kernel cache, which every PR and queue entry restores.
MANDATORY_ON_PUSH = ("preflight", "guest-image-firecracker", "licence-texts") + PUSH_LANES
# May be skipped on that push, never failed or cancelled.
MAY_SKIP_ON_PUSH = ("linux", "macos", "windows", "msrv", "docs-tracker", "agent-hooks", "fuzz",
                    "review-probe", "ios", "factor-helper")
# Not run on pull requests (operator ruling 2026-10-14): may be skipped there,
# never failed or cancelled; required on merge_group and on a push with run=true
# (a direct merge, the queue-off rollback).
NOT_ON_PR = ("msrv",)
PREFLIGHT_RUN = "needs.preflight.outputs.run == 'true'"
PRODUCER_GUARD = "github.ref == 'refs/heads/main' && github.event_name == 'workflow_dispatch'"
# The Firecracker guest: every event, except a dispatch off main (which
# builds nothing).
GUEST_IMAGE_GUARD = "github.event_name != 'workflow_dispatch' || github.ref == 'refs/heads/main'"
SAVE_IF = "save-if: ${{ github.event_name != 'merge_group' }}"
REPO = "proxenos-systems/proxenos"
NEEDS = MANDATORY_ON_PUSH + MAY_SKIP_ON_PUSH
CONTEXTS = {"pull_request": "refs/pull/1/merge",
            "merge_group": "refs/heads/gh-readonly-queue/main/pr-1-0123456789abcdef",
            "push": "refs/heads/main"}

# Every job a routing lever (vars.*_RUNNER) can send to a self-hosted runner,
# with its runs-on and timeout-minutes exactly. Each lever reads preflight's
# self_hosted_ok, so a fork's pull request stays hosted (a queue run whose
# newest entry is a fork's fails in preflight; an older fork entry in its tree
# is not checked), and a hosted runner gets the hosted timeout. None: a
# constant timeout, which must name no variable.
SELF_HOSTED_OK = "needs.preflight.outputs.self_hosted_ok == 'true'"
PR_OR_QUEUE = "(github.event_name == 'pull_request' || github.event_name == 'merge_group')"
APP_RUNS_ON = f"${{{{ {SELF_HOSTED_OK} && vars.LINUX_APP_RUNNER || 'ubuntu-22.04' }}}}"
APP_TIMEOUT = f"${{{{ {SELF_HOSTED_OK} && vars.LINUX_APP_RUNNER != '' && 45 || 75 }}}}"
LEVERS = {
    "linux": (f"${{{{ {PR_OR_QUEUE} && {SELF_HOSTED_OK} && vars.LINUX_RUNNER || 'ubuntu-latest' }}}}",
              f"${{{{ {PR_OR_QUEUE} && {SELF_HOSTED_OK} && vars.LINUX_RUNNER != '' && 45 || 105 }}}}"),
    "macos": (f"${{{{ fromJSON({SELF_HOSTED_OK} && vars.MACOS_RUNNER || '\"macos-15\"') }}}}", None),
    "windows": (f"${{{{ fromJSON({SELF_HOSTED_OK} && vars.WINDOWS_RUNNER || '\"windows-latest\"') }}}}", None),
    "linux-app-check": (APP_RUNS_ON, APP_TIMEOUT),
    "linux-app-build": (APP_RUNS_ON, APP_TIMEOUT),
    "ios": (f"${{{{ fromJSON({SELF_HOSTED_OK} && vars.IOS_RUNNER || '\"macos-26\"') }}}}", None),
}

failures = 0


def check(name, ok, detail=""):
    global failures
    print(f"{'PASS' if ok else 'FAIL'}  {name}")
    if not ok:
        failures += 1
        if detail:
            print(textwrap.indent(detail.rstrip(), "    "))


def jobs(text):
    """Job id -> its block, split on the two-space job keys under `jobs:`."""
    body = text.split("\njobs:\n", 1)[1]
    parts = re.split(r"^  (['\"]?[A-Za-z_][A-Za-z0-9_-]*['\"]?):[^\n]*\n", body, flags=re.M)
    return {key.strip("'\""): block for key, block in zip(parts[1::2], parts[2::2])}


def job_key(block, key):
    match = re.search(rf"^    {key}: (.*)$", block, flags=re.M)
    return match.group(1).strip() if match else None


def needs_of(block):
    value = job_key(block, "needs")
    if value is None:
        return []
    return [n.strip() for n in value.strip("[]").split(",")] if value.startswith("[") else [value]


def step(block, marker):
    """A step's text from its marker line up to the next step."""
    start = block.index(marker)
    following = block.find("\n      - ", start)
    return block[start:] if following == -1 else block[start:following + 1]


def cache_steps(block):
    for match in re.finditer(r"^      - uses: Swatinem/rust-cache@", block, re.M):
        yield step(block[match.start():], "- uses: Swatinem/rust-cache@")


def run_script(step_text):
    lines = step_text.split("        run: |\n", 1)[1].splitlines(keepends=True)
    kept = []
    for line in lines:
        if line.strip() and not line.startswith("          "):
            break
        kept.append(line)
    return textwrap.dedent("".join(kept))


def env_of(step_text):
    """The step's env block as written (expressions unevaluated)."""
    block = step_text.split("        env:\n", 1)[1]
    found = {}
    for line in block.splitlines():
        if not line.startswith("          ") or line.startswith("           "):
            break
        key, _, value = line.strip().partition(": ")
        found[key] = value
    return found


def needs_json(run="true", **results):
    """GitHub's toJSON(needs): every need's result + outputs (preflight's `run`)."""
    out = {name: {"result": results.get(name, "success"), "outputs": {}} for name in NEEDS}
    if run is not None:
        out["preflight"]["outputs"]["run"] = run
    return out


def structure(text, all_jobs):
    check("jobs-valid-uppercase-id", set(jobs("\njobs:\n  linux:\n    runs-on: ubuntu-latest\n"
          "  Audit: # another lane\n    runs-on: ubuntu-latest\n"
          "  'Quoted':\n    runs-on: ubuntu-latest\n"
          '  "AlsoQuoted":\n    runs-on: ubuntu-latest\n')) == {"linux", "Audit", "Quoted", "AlsoQuoted"})
    gate = all_jobs["ci-gate"]
    # Completeness, producer gating, the exact name.
    expected = set(all_jobs) - {"ci-gate"} - PRODUCERS
    declared = needs_of(gate)
    check("needs-complete", set(declared) == expected and len(declared) == len(set(declared)),
          f"missing {sorted(expected - set(declared))}, extra {sorted(set(declared) - expected)}")
    check("needs-match-table", set(declared) == set(NEEDS),
          f"workflow {sorted(declared)} vs table {sorted(NEEDS)}")
    check("producers-exist", PRODUCERS <= set(all_jobs), f"{sorted(PRODUCERS - set(all_jobs))}")
    for producer in sorted(PRODUCERS & set(all_jobs)):
        block = all_jobs[producer]
        check(f"producer-{producer}-dispatch-on-main-only", job_key(block, "if") == PRODUCER_GUARD,
              f"if: {job_key(block, 'if')}")
        chain, todo = set(), [producer]
        while todo:
            for dep in needs_of(all_jobs[todo.pop()]):
                if dep not in chain:
                    chain.add(dep)
                    todo.append(dep)
        check(f"producer-{producer}-no-preflight", "preflight" not in chain, f"needs chain {sorted(chain)}")
        check(f"producer-{producer}-cache-untouched", "save-if" not in block)
    # A dispatch tests and merges nothing; its outcome is its producers'.
    check("gate-always-but-dispatch", job_key(gate, "if") == "always() && github.event_name != 'workflow_dispatch'",
          f"if: {job_key(gate, 'if')}")
    check("gate-hosted", job_key(gate, "runs-on") == "ubuntu-latest", f"runs-on: {job_key(gate, 'runs-on')}")
    check("gate-no-display-name", job_key(gate, "name") is None,
          "a `name:` would rename the check the ruleset and preflight look up")
    others = [p.name for p in WORKFLOW.parent.glob("*.y*ml")
              if p != WORKFLOW and re.search(r"^  ci-gate:$|^    name: ci-gate$", p.read_text(), re.M)]
    check("gate-name-unique", not others, f"also in {others}")
    # Running the extracted body cannot see a step guard or a removed CI call.
    verdict = step(gate, "- name: Verdict over every gate job")
    check("gate-verdict-unconditional", not re.search(r"^        if:", verdict, re.M), verdict[:300])
    hooks = all_jobs["agent-hooks"]
    check("agent-hooks-gate-table-wired", "      - name: ci-gate table (scripts/ci-gate-table.py)\n"
          "        run: python3 scripts/ci-gate-table.py\n" in hooks)
    check("agent-hooks-filter-table-wired", "      - name: change-filter table (scripts/ci-change-filter-table.py)\n"
          "        run: python3 scripts/ci-change-filter-table.py\n" in hooks)
    # Q8 adds main gate caches beside the producers; the budget covers both.
    cleanup = WORKFLOW.with_name("cache-cleanup.yml").read_text()
    check("cache-budget-main-scope", "# becomes (open PRs x their caches) + main's caches," in cleanup)

    # The triggers: the queue's run, beside the PR and main-push runs, and the
    # on-demand dispatch that carries the producers.
    triggers = text.split("\non:\n", 1)[1].split("\n\n", 1)[0]
    for trigger in ("  push:\n    branches: [main]\n", "  pull_request:\n",
                    "  merge_group:\n    types: [checks_requested]\n", "  workflow_dispatch:\n"):
        check(f"trigger-{trigger.split(':')[0].strip()}", trigger in triggers + "\n", triggers)

    # Every lane behind preflight keeps `needs: preflight`, so a failed
    # preflight skips it (red at ci-gate). Only the PUSH_LANES admit a push.
    for name in NEEDS:
        if name in ("preflight", "guest-image-firecracker", "licence-texts"):
            continue
        block = all_jobs[name]
        guard = job_key(block, "if") or ""
        check(f"guard-{name}-needs-preflight", "preflight" in needs_of(block), f"needs {needs_of(block)}")
        if name in PUSH_LANES:
            check(f"guard-{name}-admits-push", guard == f"{PREFLIGHT_RUN} || github.event_name == 'push'", guard)
        elif name in NOT_ON_PR:
            check(f"guard-{name}-queue-and-push", guard == f"{PREFLIGHT_RUN} && (github.event_name == 'merge_group' "
                  "|| github.event_name == 'push')", guard)
        else:
            check(f"guard-{name}-preflight-only", PREFLIGHT_RUN in guard and "event_name" not in guard
                  and "always()" not in guard, guard)
    guest = all_jobs["guest-image-firecracker"]
    check("guard-guest-image-all-but-dispatch-off-main", job_key(guest, "if") == GUEST_IMAGE_GUARD
          and needs_of(guest) == ["licence-texts"], f"needs {needs_of(guest)}, if: {job_key(guest, 'if')}")
    licences = all_jobs["licence-texts"]
    check("guard-licence-texts-all-but-dispatch-off-main", job_key(licences, "if") == GUEST_IMAGE_GUARD
          and needs_of(licences) == [], f"needs {needs_of(licences)}, if: {job_key(licences, 'if')}")

    # A dispatch never cancels another dispatch's in-flight producers; every
    # other run keeps newest-wins within its group, and main's group is per
    # event and commit.
    check("concurrency-dispatch-never-cancels",
          "\nconcurrency:\n  group: ${{ github.workflow }}-${{ github.ref == 'refs/heads/main' && "
          "format('{0}-{1}', github.event_name, github.sha) || github.ref }}\n"
          "  cancel-in-progress: ${{ github.event_name != 'workflow_dispatch' }}\n" in text)

    # Queue runs restore main's caches and write none; producers are untouched.
    repeated = ("      - uses: Swatinem/rust-cache@v2\n        with:\n          " + SAVE_IF + "\n"
                "      - uses: Swatinem/rust-cache@v2\n        with:\n          save-if: true\n")
    check("cache-scan-each-occurrence", [SAVE_IF in cache for cache in cache_steps(repeated)] == [True, False])
    for name in NEEDS:
        block = all_jobs[name]
        for cache in cache_steps(block):
            check(f"cache-{name}-no-queue-save", SAVE_IF in cache, cache)

    # The two app jobs run one setup block, written twice: a composite action
    # would hide each job's rust-cache step from the rows above. Everything
    # from `steps:` through "Wait for the disk cleanup" must match, bun aside
    # (only the bundle needs it), so a fix to the apt list, protoc or the
    # disk cleanup cannot land in one job alone.
    def found_step(block, marker):
        """step(), or None when the marker is gone (a renamed or removed step
        is a FAIL row, never a traceback)."""
        return step(block, marker) if marker in block else None

    def app_setup(name):
        block = all_jobs[name]
        wait = found_step(block, "      - name: Wait for the disk cleanup\n")
        if wait is None or "    steps:\n" not in block:
            return f"{name}: no steps: block or no 'Wait for the disk cleanup' step\n"
        setup = block[block.index("    steps:\n"):block.index(wait)] + wait
        return re.sub(r"      - uses: oven-sh/setup-bun@[^\n]*\n(?:        [^\n]*\n)*", "", setup)
    check_setup, build_setup = app_setup("linux-app-check"), app_setup("linux-app-build")
    check("app-jobs-share-setup", check_setup == build_setup,
          "".join(difflib.unified_diff(check_setup.splitlines(keepends=True), build_setup.splitlines(keepends=True),
                                       "linux-app-check", "linux-app-build")))

    # linux-app-check skips its checks only on a push whose lanes preflight
    # skipped (the tree already passed them) AND that has nothing to seed (an
    # exact cache hit, or a self-hosted runner with no rust-cache). Every
    # other event, a PR above all, runs them. The nextest install carries the
    # same rule inside its hosted-only guard, or a cache-miss push would run
    # the tests with no nextest.
    runs_checks = ("needs.preflight.outputs.run == 'true' || "
                   "(runner.environment == 'github-hosted' && steps.cache.outputs.cache-hit != 'true')")
    app_check = all_jobs["linux-app-check"]
    for label, marker, want in (
            ("clippy", "      - name: clippy (proxenos-app, desktop)\n", runs_checks),
            ("nextest-install", "      - name: Install cargo-nextest\n",
             f"runner.environment == 'github-hosted' && ({runs_checks})"),
            ("test", "      - name: test (proxenos-app, desktop)\n", runs_checks),
            ("doc", "      - name: doc (proxenos-app, desktop)\n", runs_checks)):
        found = found_step(app_check, marker)
        guard = re.search(r"^        if: (.*)$", found, re.M) if found else None
        check(f"app-check-{label}-skips-only-up-to-date-push", guard is not None and guard.group(1) == want,
              guard.group(1) if guard else f"no step or no if: ({marker.strip()})")
    notice = found_step(app_check, "      - name: Nothing to check or refresh\n") or ""
    check("app-check-notice-is-the-complement",
          "        if: needs.preflight.outputs.run != 'true' && (runner.environment != 'github-hosted' || "
          "steps.cache.outputs.cache-hit == 'true')\n" in notice, notice or "no 'Nothing to check or refresh' step")
    check("app-cache-step-has-id", all("        id: cache\n" in next(cache_steps(all_jobs[n]), "")
                                         for n in ("linux-app-check", "linux-app-build")))

    # The guests serve pull requests and merge-queue runs (queue runs since
    # 2026-12-09); push runs of `linux` are hosted, with the hosted budget. With
    # the lever unset every run queued after the unset is hosted and restores the entry
    # linux-hosted-cache.yml writes on main. That entry matches only on the
    # same shared key, the same CARGO* environment (the workflow `env`, with
    # no job-level env beside it) and the same toolchain file.
    linux = all_jobs["linux"]
    check("linux-guests-pr-and-queue", job_key(linux, "runs-on") == LEVERS["linux"][0],
          f"runs-on: {job_key(linux, 'runs-on')}")
    check("linux-timeout-guests-45-hosted-105", job_key(linux, "timeout-minutes") == LEVERS["linux"][1],
          f"timeout-minutes: {job_key(linux, 'timeout-minutes')}")
    refresh_text = WORKFLOW.with_name("linux-hosted-cache.yml").read_text()
    refresh = jobs(refresh_text).get("refresh-linux-cache", "")
    linux_cache, refresh_cache = next(cache_steps(linux), ""), next(cache_steps(refresh), "")
    workspaces = "          workspaces: |\n            . -> target\n            spikes/iroh-mesh -> target\n"
    check("linux-cache-shared-key", all("          shared-key: linux\n" in cache and workspaces in cache
                                        for cache in (linux_cache, refresh_cache)), linux_cache + refresh_cache)

    def workflow_env(workflow):
        block = workflow.split("\nenv:\n", 1)[1] if "\nenv:\n" in workflow else ""
        end = re.search(r"^(?!  )", block, re.M)
        return (block[:end.start()] if end else block).rstrip("\n")
    check("linux-cache-same-env", workflow_env(text) == workflow_env(refresh_text) != ""
          and not re.search(r"^    env:", linux + refresh, re.M),
          f"ci.yml {workflow_env(text)!r} vs refresh {workflow_env(refresh_text)!r}")
    check("linux-cache-refresh-hosted", job_key(refresh, "runs-on") == "ubuntu-latest",
          f"runs-on: {job_key(refresh, 'runs-on')}")
    check("linux-cache-refresh-saves-main-only",
          "          save-if: ${{ github.ref == 'refs/heads/main' }}\n" in refresh_cache, refresh_cache)

    # The refresh builds what `linux` builds, so it needs the same disk: a path
    # added to one cleanup and not the other ENOSPCs the refresh, which then
    # saves a partial entry exact for its key (cache-on-failure). As
    # app-jobs-share-setup does for the app jobs.
    def free_disk_lines(block):
        found = found_step(block, "      - name: Free up runner disk\n") or ""
        return re.findall(r"^          sudo rm -rf .*$", found, re.M)
    linux_free, refresh_free = free_disk_lines(linux), free_disk_lines(refresh)
    check("free-disk-lines-match", linux_free == refresh_free != [],
          f"ci.yml linux {linux_free!r} vs refresh {refresh_free!r}")

    # The refresh builds what the lane builds on hosted, or main's entry lacks
    # what a hosted queue run (the failover) needs. Every cargo command in the lane's hosted steps
    # is either built by the refresh (nextest with its test filters dropped
    # against the refresh's with --no-run, which each must carry) or one of
    # RUN_ONLY, whose dependency builds the others already make or which
    # build nothing; the refresh runs none of RUN_ONLY. The apt lines match.
    # Self-hosted-only steps (the Firecracker live tier) never run hosted.
    # Fail closed: a `run:` line that calls cargo in any other shape (`if !
    # cargo …`, `FOO=1 cargo …`, `time cargo …`) is UNCLASSIFIED and fails
    # the row, so the two lists cannot drift through a shape it cannot read.
    RUN_ONLY = ("cargo fmt ", "cargo test --doc ", "cargo doc --no-deps ", "cargo tree ")
    def hosted_commands(block):
        found = []
        for chunk in block.split("\n      - ")[1:]:
            if re.search(r"^        if: runner\.environment == 'self-hosted'", chunk, re.M):
                continue
            lines = chunk.splitlines()
            for i, line in enumerate(lines):
                run = re.match(r"(?:        )?run: (.*)$", line)
                if not run:
                    continue
                if run[1] in ("|", ">-"):
                    body = []
                    for more in lines[i + 1:]:
                        if not more.startswith("          "):
                            break
                        if body and body[-1].endswith("\\"):
                            body[-1] = body[-1][:-1] + more.strip()
                        else:
                            body.append(more.strip())
                    script = [" ".join(body)] if run[1] == ">-" else body
                else:
                    script = [run[1]]
                for text in script:
                    if not text or text.startswith("#"):
                        continue
                    if text.startswith(("cargo ", "sudo apt-get")):
                        found.append(text)
                        continue
                    found += re.findall(r"\$\((cargo [^)]*)\)", text)
                    if re.search(r"(?:^|[\s;&|(`'\"])cargo\s", re.sub(r"\$\(cargo [^)]*\)", "", text)):
                        found.append("UNCLASSIFIED " + text)
        return found
    lane, built = hosted_commands(linux), hosted_commands(refresh)
    # The spike's own tests (`cargo test --manifest-path …`, its own workspace,
    # which nextest's `--workspace` never builds) are built the same way: the
    # refresh carries the lane's command with `--no-run`.
    BUILT_WITH_NO_RUN = ("cargo nextest run", "cargo test --manifest-path ")
    def normal(cmd):
        if cmd.startswith("cargo nextest run"):
            cmd = re.sub(r" -E '[^']*'| --no-tests=fail", "", cmd)
        if cmd.startswith(BUILT_WITH_NO_RUN):
            cmd = cmd.removesuffix(" --no-run")
        return cmd
    no_run = [cmd for cmd in built if cmd.startswith(BUILT_WITH_NO_RUN)]
    lane_built = sorted(normal(c) for c in lane if not c.startswith(RUN_ONLY))
    check("linux-cache-refresh-builds-the-lane",
          no_run != [] and all(cmd.endswith(" --no-run") for cmd in no_run)
          and not any(cmd.startswith(RUN_ONLY) for cmd in built)
          and lane_built == sorted(normal(c) for c in built)
          and not any(c.startswith("UNCLASSIFIED ") for c in lane + built)
          and any(c.startswith("sudo apt-get") for c in built),
          "lane:\n  " + "\n  ".join(lane) + "\nrefresh:\n  " + "\n  ".join(built))
    # It skips the build on an exact hit (nothing to refresh), and nowhere
    # else; every build step runs even after an earlier one failed
    # (`!cancelled()`), and the entry is saved anyway (`cache-on-failure`), so
    # a red refresh still keeps whatever it built.
    build_steps = [c for c in refresh.split("\n      - ")[1:]
                   if "cargo " in c or "apt-get" in c or "install-action" in c]
    check("linux-cache-refresh-skips-exact-hit", build_steps != [] and all(
          "        if: ${{ !cancelled() && steps.cache.outputs.cache-hit != 'true' }}\n" in c
          for c in build_steps), "\n".join(c.splitlines()[0] for c in build_steps))
    check("linux-cache-refresh-saves-on-failure", "          cache-on-failure: true\n" in refresh_cache,
          refresh_cache)
    # Triggers: every input of rust-cache's key, so a key change refreshes
    # main the same day. rust-cache v2 hashes the toolchain files and
    # .cargo/config.toml under each workspace, nested ones included
    # (`${root}/**/.cargo/config.toml`); one group per ref that never cancels,
    # so neither a branch dispatch nor the daily run kills main's saving run.
    check("linux-cache-refresh-triggers-on-key-inputs",
          '    paths: ["**/Cargo.toml", "**/Cargo.lock", "**/rust-toolchain", "**/rust-toolchain.toml", '
          '"**/.cargo/config.toml"]\n' in refresh_text and "\n  workflow_dispatch:\n" in refresh_text
          and "\n  schedule:\n" in refresh_text)
    check("linux-cache-refresh-concurrency-per-ref-never-cancels",
          "concurrency:\n  group: linux-hosted-cache-${{ github.ref }}\n  cancel-in-progress: false\n"
          in refresh_text)

    # Preflight's lookup needs actions: read and `route`'s queue tripwire
    # pull-requests: read; job-level permissions replace the workflow's, so
    # contents is restated. Nothing more: the token stays read-only.
    pre = all_jobs["preflight"]
    perms = [line.split("#", 1)[0].strip() for line in job_permissions(pre).splitlines()]
    check("preflight-permissions", perms == ["contents: read", "actions: read", "pull-requests: read"], repr(perms))
    check("preflight-self-hosted-ok-output",
          "      self_hosted_ok: ${{ steps.route.outputs.self_hosted_ok }}\n" in pre)
    check("preflight-route-env", env_of(step(pre, "- id: route")) == {
        "EVENT": "${{ github.event_name }}", "REPO": "${{ github.repository }}",
        "HEAD_REPO": "${{ github.event.pull_request.head.repo.full_name }}",
        "HEAD_REF": "${{ github.event.merge_group.head_ref }}",
        "BASE_REF": "${{ github.event.merge_group.base_ref }}"},
          repr(env_of(step(pre, "- id: route"))))
    route_step = step(pre, "- id: route")
    # A crash, a hung lookup or a tripped queue fails preflight (and the run)
    # rather than quietly sending a queue run to hosted runners.
    check("preflight-route-fails-loud", not re.search(r"^\s*continue-on-error\s*:", route_step, flags=re.M)
          and "        timeout-minutes: 2\n" in route_step, route_step[:200])
    check("preflight-token", "    env:\n      GH_TOKEN: ${{ github.token }}\n" in pre)
    decide = step(pre, "- id: decide")
    check("preflight-decide-env", env_of(decide) == {"EVENT": "${{ github.event_name }}",
                                                     "SHA": "${{ github.sha }}",
                                                     "REPO": "${{ github.repository }}",
                                                     "REF": "${{ github.ref }}"}, repr(env_of(decide)))

    # The linux lane never passes a suite by skipping it: each REQUIRE turns
    # that suite's DEFERRED/skip exits into failures, on both runner kinds.
    nextest = step(all_jobs["linux"], "- name: test (nextest, serial-sandboxes enforced)")
    check("linux-nextest-require-env", env_of(nextest) == {"PROXENOS_REQUIRE_LANDLOCK": '"1"',
                                                           "PROXENOS_REQUIRE_LIVE_SANDBOX": '"1"',
                                                           "PROXENOS_REQUIRE_SSH_TOOLS": '"1"',
                                                           # Not a REQUIRE: a failed micro-VM test shows its guest's boot
                                                           # (owed/release-readiness/t13/199).
                                                           "PROXENOS_TEST_PROXD_LOG":
                                                               '"warn,proxenos_sandbox::backend::firecracker=info"'},
          repr(env_of(nextest)))
    # Hosted, the hard RLIMIT_NOFILE (65536) admits no 9p share; the step
    # raises it to the daemon's NOFILE_TARGET before nextest inherits it.
    script = run_script(nextest)
    raise_ = ('if [ "${{ runner.environment }}" = github-hosted ]; then\n'
              "  sudo prlimit --pid $$ --nofile=262144:262144\nfi\n")
    check("linux-hosted-nofile-raised", raise_ in script
          and script.index(raise_) < script.find("cargo nextest run --workspace --exclude proxenos-factor --exclude proxenos-piv-card --profile ci"), script)
    # Below the target on either runner kind, the step fails before nextest
    # with the cause named, not twenty minutes later as a refused create.
    floor = re.compile(r'if \[ "\$hard" != unlimited \] && \[ "\$hard" -lt 262144 \]; then\n'
                       r'  echo "::error::RLIMIT_NOFILE hard=\$hard[^\n]*"\n'
                       r'  exit 1\nfi\n')
    block = floor.search(script)
    check("linux-nofile-below-target-fails-fast", block is not None
          and block.start() < script.find("cargo nextest run --workspace --exclude proxenos-factor --exclude proxenos-piv-card --profile ci"), script)

    # The Firecracker live tier (t13/139) is pinned whole, comments aside: its
    # `if:`, its env (the require switch among it), no other key (no
    # continue-on-error), and its script, which has no exit 0, whose
    # /dev/kvm arm fails the step, and whose nextest line swallows nothing.
    # Any edit to the step fails this row until FC_LIVE_STEP
    # is updated on purpose in the same change. A comment line holding `${{`
    # fails it too: GitHub expands an expression in `run:` text before the
    # shell sees it, comment lines included, so it could add a command.
    fc_found = found_step(all_jobs["linux"], "      - name: test (firecracker live tier, self-hosted only)\n")
    fc_live = code(fc_found) if fc_found else "no 'test (firecracker live tier, self-hosted only)' step\n"
    fc_hidden = [line for line in (fc_found or "").splitlines() if line.lstrip().startswith("#") and "${{" in line]
    check("linux-fc-live-step-exact", fc_live == FC_LIVE_STEP and not fc_hidden,
          "".join(difflib.unified_diff(FC_LIVE_STEP.splitlines(keepends=True), fc_live.splitlines(keepends=True),
                                       "FC_LIVE_STEP", "ci.yml")) + "".join(f"comment with an expression: {line}\n" for line in fc_hidden))


def verdict_rows(gate):
    verdict = step(gate, "- name: Verdict over every gate job")
    check("verdict-env", env_of(verdict) == {"NEEDS": "${{ toJSON(needs) }}",
                                             "EVENT": "${{ github.event_name }}",
                                             "REF": "${{ github.ref }}"}, repr(env_of(verdict)))
    script = run_script(verdict)

    def verdict_row(name, want, needs, event, ref=None):
        env = dict(os.environ, NEEDS=needs if isinstance(needs, str) else json.dumps(needs),
                   EVENT=event, REF=ref or CONTEXTS[event])
        result = subprocess.run(["bash", "-c", script], env=env, capture_output=True, text=True)
        green = result.returncode == 0
        check(f"verdict-{name}", green == want,
              f"want {'green' if want else 'red'}, exit {result.returncode}\n{result.stdout}{result.stderr}")

    for event in CONTEXTS:
        verdict_row(f"{event}-all-success", True, needs_json(), event)
        for need in NEEDS:
            for bad in ("failure", "cancelled", "skipped", "neutral"):
                # msrv skipped on a pull_request passes; on merge_group, or on a
                # push preflight could not prove tested (run=true), it fails.
                allowed = bad == "skipped" and need in NOT_ON_PR and event == "pull_request"
                verdict_row(f"{event}-{need}-{bad}", allowed, needs_json(**{need: bad}), event)
        for label, run in (("absent", None), ("empty", ""), ("upper", "TRUE"), ("garbage", "yes"),
                           ("bool", True), ("null", "null")):
            verdict_row(f"{event}-run-{label}", False, needs_json(run=run), event)
        if event != "push":
            verdict_row(f"{event}-run-false", False, needs_json(run="false"), event)
            verdict_row(f"{event}-run-false-on-main-ref", False,
                        needs_json(run="false", **{n: "skipped" for n in MAY_SKIP_ON_PUSH}),
                        event, "refs/heads/main")
    verdict_row("malformed-needs", False, "not json{", "pull_request")
    # The ruling's rows, spelled out beside the loop that also makes them.
    verdict_row("pr-msrv-skipped-green", True, needs_json(msrv="skipped"), "pull_request")
    verdict_row("queue-msrv-skipped-red", False, needs_json(msrv="skipped"), "merge_group")
    verdict_row("queue-msrv-success-green", True, needs_json(msrv="success"), "merge_group")
    verdict_row("direct-merge-msrv-skipped-red", False, needs_json(msrv="skipped"), "push")
    verdict_row("direct-merge-msrv-success-green", True, needs_json(msrv="success"), "push")
    verdict_row("push-skip-guest-image-skipped-red", False,
                needs_json(run="false", **{n: "skipped" for n in MAY_SKIP_ON_PUSH + ("guest-image-firecracker",)}),
                "push")
    verdict_row("direct-merge-guest-image-skipped-red", False, needs_json(**{"guest-image-firecracker": "skipped"}),
                "push")
    # Only the job guard keeps a dispatch out: the verdict itself refuses
    # run=false there, so dropping the guard cannot pass a dispatch silently.
    verdict_row("dispatch-run-false-red", False,
                needs_json(run="false", **{n: "skipped" for n in NEEDS if n != "preflight"}),
                "workflow_dispatch", "refs/heads/main")
    verdict_row("push-other-branch-run-false", False,
                needs_json(run="false", **{n: "skipped" for n in MAY_SKIP_ON_PUSH}), "push", "refs/heads/other")

    # The post-merge skip: the permitted lanes in any mix of success and
    # skipped are green; any failure, cancellation or mandatory skip is red.
    subsets_ok = True
    for mask in itertools.product(("success", "skipped"), repeat=len(MAY_SKIP_ON_PUSH)):
        needs = needs_json(run="false", **dict(zip(MAY_SKIP_ON_PUSH, mask)))
        env = dict(os.environ, NEEDS=json.dumps(needs), EVENT="push", REF="refs/heads/main")
        if subprocess.run(["bash", "-c", script], env=env, capture_output=True).returncode != 0:
            subsets_ok = False
            print(f"    red on {mask}")
    check(f"verdict-push-skip-all-{2 ** len(MAY_SKIP_ON_PUSH)}-subsets-green", subsets_ok)
    every_skipped = {n: "skipped" for n in MAY_SKIP_ON_PUSH}
    verdict_row(f"push-skip-{len(MAY_SKIP_ON_PUSH)}-skipped-{len(MANDATORY_ON_PUSH)}-mandatory-green", True,
                needs_json(run="false", **every_skipped), "push")
    for need in NEEDS:
        for bad in ("failure", "cancelled", "neutral"):
            verdict_row(f"push-skip-{need}-{bad}", False, needs_json(run="false", **{**every_skipped, need: bad}), "push")
    for need in MANDATORY_ON_PUSH:
        verdict_row(f"push-skip-mandatory-{need}-skipped", False,
                    needs_json(run="false", **{**every_skipped, need: "skipped"}), "push")


FAKE_GH = """#!/usr/bin/env python3
import json, os, re, sys
case = json.load(open(os.environ["GH_CASE"]))
args = sys.argv[1:]
with open(os.environ["GH_LOG"], "a") as log:
    log.write(" ".join(args) + "\\n")
if len(args) != 2 or args[0] != "api":
    sys.exit(99)
repo = "repos/" + os.environ["REPO"] + "/actions/"
jobs = re.fullmatch(re.escape(repo) + r"runs/([0-9]+)/jobs\\?(.*)", args[1])
if args[1].startswith(repo + "workflows/ci.yml/runs?"):
    body = case.get("runs", {"total_count": 0, "workflow_runs": []})
elif jobs:
    body = case.get("jobs", {}).get(jobs.group(1), {"total_count": 0, "jobs": []})
    if isinstance(body, list):  # one job list per attempt; filter=latest keeps the last
        picked = body if "filter=all" in jobs.group(2).split("&") else body[-1:]
        body = {"jobs": [job for attempt in picked for job in attempt]}
else:
    sys.exit(99)
if body == "error":
    print("gh: HTTP 502 Bad Gateway", file=sys.stderr)
    sys.exit(1)
print(body if isinstance(body, str) else json.dumps(body))
"""


def git_env(home):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_CONFIG_GLOBAL=os.devnull, GIT_CONFIG_NOSYSTEM="1", HOME=str(home),
               GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")
    return env


def preflight_rows(all_jobs, root):
    script = run_script(step(all_jobs["preflight"], "- id: decide"))
    env = git_env(root)
    repo = root / "repo"

    def git(*args):
        return subprocess.run(["git", "-C", str(repo), *args], env=env, check=True,
                              capture_output=True, text=True).stdout.strip()

    # base -> pr; main merges pr unchanged (tree == pr), or after an interim
    # commit (tree differs); a direct single-parent push.
    repo.mkdir()
    git("init", "-q", "-b", "main")
    (repo / "a").write_text("base\n")
    git("add", "a"); git("commit", "-q", "-m", "base")
    git("checkout", "-q", "-b", "pr")
    (repo / "p").write_text("pr\n")
    git("add", "p"); git("commit", "-q", "-m", "pr")
    git("checkout", "-q", "main")
    git("merge", "-q", "--no-ff", "-m", "merge", "pr")
    same = git("rev-parse", "HEAD")
    git("checkout", "-q", "-b", "interim", "main~1")
    (repo / "i").write_text("interim\n")
    git("add", "i"); git("commit", "-q", "-m", "interim")
    direct = git("rev-parse", "HEAD")
    git("merge", "-q", "--no-ff", "-m", "merge", "pr")
    differs = git("rev-parse", "HEAD")

    bin_dir = root / "bin"
    bin_dir.mkdir()
    (bin_dir / "gh").write_text(FAKE_GH)
    (bin_dir / "gh").chmod(0o755)
    fixture, calls, output = root / "gh-case.json", root / "gh-calls", root / "output"

    def run(id_, sha, attempt=1, path=".github/workflows/ci.yml", event="merge_group"):
        return {"id": id_, "path": path, "event": event, "head_sha": sha, "run_attempt": attempt}

    def job(id_, conclusion="success", attempt=1, name="ci-gate"):
        return {"name": name, "conclusion": conclusion, "run_id": id_, "run_attempt": attempt}

    def runs(*items):
        return {"total_count": len(items), "workflow_runs": list(items)}

    def jobs_of(*items):
        return {"total_count": len(items), "jobs": list(items)}

    # want None: the step must FAIL, write no output and name itself with ::error::.
    def row(name, want, sha, event="push", says=(), gh=None, warns=False, gh_calls=None, ref=None):
        fixture.write_text(json.dumps(gh or {}))
        calls.write_text("")
        output.write_text("")
        run_env = dict(env, PATH=str(bin_dir) + os.pathsep + env["PATH"], GH_CASE=str(fixture),
                       GH_LOG=str(calls), GITHUB_OUTPUT=str(output), GH_TOKEN="fake",
                       EVENT=event, SHA=sha, REPO=REPO, REF=ref or CONTEXTS.get(event, "refs/heads/main"))
        result = subprocess.run(["bash", "-c", script], cwd=repo, env=run_env, capture_output=True, text=True)
        log = result.stdout + result.stderr
        problems = []
        if want is None:
            if result.returncode == 0 or output.read_text() != "" or "::error::" not in log:
                problems.append(f"want a failure: exit {result.returncode}, output {output.read_text()!r}")
        elif result.returncode != 0 or output.read_text() != f"run={str(want).lower()}\n":
            problems.append(f"exit {result.returncode}, output {output.read_text()!r}, want run={want}")
        for text in says:
            if text not in log:
                problems.append(f"log lacks {text!r}")
        if ("::warning::" in log) != warns:
            problems.append("a ::warning:: was " + ("expected" if warns else "not expected"))
        logged = calls.read_text().splitlines()
        if gh_calls is not None and logged != gh_calls:
            problems.append(f"gh calls {logged} != {gh_calls}")
        check(f"preflight-{name}", not problems, "\n".join(problems) + "\n" + log)

    fall = "no green merge_group run for "
    runs_url = f"api repos/{REPO}/actions/workflows/ci.yml/runs?event=merge_group&head_sha={differs}&per_page=100"
    jobs_url = f"api repos/{REPO}/actions/runs/101/jobs?filter=latest&per_page=100"
    green = {"runs": runs(run(101, differs)), "jobs": {"101": jobs_of(job(101, name="linux"), job(101))}}

    # GitHub defaults an omitted jobs filter to latest, not all attempts.
    fixture.write_text(json.dumps({"jobs": {"101": [[job(101, "failure")], [job(101)]]}}))
    calls.write_text("")
    filter_env = dict(env, GH_CASE=str(fixture), GH_LOG=str(calls), REPO=REPO)
    response = subprocess.run([str(bin_dir / "gh"), "api", jobs_url.removeprefix("api ").replace("filter=latest&", "")],
                              env=filter_env, capture_output=True, text=True)
    check("preflight-jobs-default-filter-latest", response.returncode == 0
          and json.loads(response.stdout)["jobs"] == [job(101)], response.stdout + response.stderr)

    row("pull-request-runs", True, differs, event="pull_request", gh_calls=[])
    row("merge-group-runs", True, differs, event="merge_group", gh_calls=[])
    # A dispatch carries the producers only, whatever the commit's history.
    for label, sha in (("tree-equal", same), ("tree-differs", differs), ("direct", direct)):
        row(f"dispatch-{label}-skips", False, sha, event="workflow_dispatch",
            says=("workflow_dispatch on main — the bundle producers only",), gh_calls=[])
    # Off main the producers skip, so the run would be green and build nothing.
    for label, ref in (("branch", "refs/heads/feat/x"), ("tag", "refs/tags/v0.29.0")):
        row(f"dispatch-off-main-{label}-fails", None, same, event="workflow_dispatch", ref=ref,
            says=(ref, "gh workflow run ci.yml --ref main"), gh_calls=[])
    row("queue-green-skips", False, differs, says=("merge_group run 101 passed ci-gate",),
        gh=green, gh_calls=[runs_url, jobs_url])
    row("no-queue-run-tree-equal-skips", False, same, says=(fall + same, "Merge tree == tested"))
    row("no-queue-run-tree-differs-runs", True, differs, says=(fall + differs, "interim changes"))
    row("no-queue-run-direct-push-runs", True, direct, says=(fall + direct, "Not a 2-parent merge"))
    for conclusion in ("failure", "cancelled", "skipped", None):
        row(f"queue-ci-gate-{conclusion}-runs", True, differs, says=(fall + differs,),
            gh={"runs": runs(run(101, differs)), "jobs": {"101": jobs_of(job(101, conclusion))}})
    row("queue-ci-gate-missing-runs", True, differs, says=(fall + differs,),
        gh={"runs": runs(run(101, differs)), "jobs": {"101": jobs_of(job(101, name="linux"))}})
    row("queue-ci-gate-duplicated-runs", True, differs,
        gh={"runs": runs(run(101, differs)), "jobs": {"101": jobs_of(job(101), job(101))}})
    for label, wrong in (("workflow", dict(path=".github/workflows/branch-bundles.yml")),
                         ("event", dict(event="pull_request")), ("sha", dict(sha=same))):
        bad_run = run(101, wrong.pop("sha", differs), **wrong)
        row(f"queue-wrong-{label}-runs", True, differs, says=(fall + differs,),
            gh={"runs": runs(bad_run), "jobs": {"101": jobs_of(job(101))}})
    row("queue-old-green-latest-red-runs", True, differs,
        gh={"runs": runs(run(101, differs, attempt=2)),
            "jobs": {"101": [[job(101)], [job(101, "failure", attempt=2)]]}})
    row("queue-old-red-latest-green-skips", False, differs,
        gh={"runs": runs(run(101, differs, attempt=2)),
            "jobs": {"101": [[job(101, "failure")], [job(101, attempt=2)]]}})
    row("queue-stale-attempt-runs", True, differs,
        gh={"runs": runs(run(101, differs, attempt=2)), "jobs": {"101": jobs_of(job(101))}})
    row("queue-job-of-another-run-runs", True, differs,
        gh={"runs": runs(run(101, differs)), "jobs": {"101": jobs_of(job(202))}})
    row("queue-second-run-green-skips", False, differs, says=("merge_group run 202 passed",),
        gh={"runs": runs(run(101, differs), run(202, differs)),
            "jobs": {"101": jobs_of(job(101, "failure")), "202": jobs_of(job(202))}})
    for label, sha, want in (("tree-equal-skips", same, False), ("tree-differs-runs", differs, True)):
        row(f"runs-api-error-{label}", want, sha, warns=True, says=(fall + sha,), gh={"runs": "error"})
    row("jobs-api-error-runs", True, differs, warns=True, says=(fall + differs,),
        gh={"runs": runs(run(101, differs)), "jobs": {"101": "error"}})
    for label, body in (("not-json", "<html>"), ("no-run-list", {}), ("run-list-null", {"workflow_runs": None})):
        row(f"runs-malformed-{label}-runs", True, differs, warns=True, gh={"runs": body})
    for label, body in (("not-json", "<html>"), ("no-job-list", {})):
        row(f"jobs-malformed-{label}-runs", True, differs, warns=True,
            gh={"runs": runs(run(101, differs)), "jobs": {"101": body}})
    row("runs-malformed-attempt-runs", True, differs, warns=True,
        gh={"runs": runs(dict(run(101, differs), run_attempt="1;x")), "jobs": {"101": jobs_of(job(101))}})
    for label, attempt in (("null", None), ("zero", 0), ("negative", -1), ("fractional", 1.5)):
        row(f"runs-{label}-attempt-runs", True, differs, warns=True,
            gh={"runs": runs(run(101, differs, attempt=attempt)),
                "jobs": {"101": jobs_of(job(101, attempt=attempt))}})
    missing_run, missing_job = run(101, differs), job(101)
    del missing_run["run_attempt"]
    del missing_job["run_attempt"]
    row("runs-missing-attempt-runs", True, differs, warns=True,
        gh={"runs": runs(missing_run), "jobs": {"101": jobs_of(missing_job)}})
    row("runs-string-id-runs", True, differs, warns=True,
        gh={"runs": runs(dict(run(101, differs), id="101")), "jobs": {"101": jobs_of(job(101))}})


DIRECTIVES = ("[skip ci]", "[ci skip]", "[no ci]", "[skip actions]", "[actions skip]")


def directive_rows(all_jobs, root):
    pre = all_jobs["preflight"]
    gate_step = step(pre, "- name: No push-skip directive in what will land")
    check("directive-before-decide", pre.index("- name: No push-skip directive") < pre.index("- id: decide"))
    check("directive-guard", "        if: github.event_name == 'pull_request' || github.event_name == 'merge_group'\n"
          in gate_step, gate_step[:300])
    check("directive-env", env_of(gate_step) == {
        "EVENT": "${{ github.event_name }}",
        "BASE": "${{ github.event.merge_group.base_sha || github.event.pull_request.base.sha }}",
        "HEAD_SHA": "${{ github.event.merge_group.head_sha || github.event.pull_request.head.sha }}",
        "TITLE": "${{ github.event.pull_request.title }}"}, repr(env_of(gate_step)))
    # The checkout depth, evaluated with GitHub's `&&`/`||` (each returns an
    # operand; 0 is falsy, so a `cond && 0 ||` arm falls through): a PR and a
    # queue entry need all of history, a push the merge and its parents, a
    # dispatch nothing.
    depth = re.search(r"^          fetch-depth: \$\{\{ (.*) \}\}$", pre, re.M)
    arms = re.fullmatch(r"((?:github\.event_name == '\w+' && \d+ \|\| )+)(\d+)", depth.group(1)) if depth else None
    def fetch_depth(event):
        for name, value in re.findall(r"github\.event_name == '(\w+)' && (\d+) \|\| ", arms.group(1)):
            if name == event and int(value):
                return int(value)
        return int(arms.group(2))
    for event, want in (("pull_request", 0), ("merge_group", 0), ("push", 2), ("workflow_dispatch", 1)):
        got = fetch_depth(event) if arms else None
        check(f"directive-fetch-depth-{event}", got == want, f"{depth.group(0) if depth else 'no fetch-depth'}: {got}")
    script = run_script(gate_step)
    env = git_env(root)
    repo = root / "scan"

    def git(*args, stdin=None):
        return subprocess.run(["git", "-C", str(repo), *args], env=env, check=True, input=stdin,
                              capture_output=True, text=True).stdout.strip()

    repo.mkdir()
    git("init", "-q", "-b", "main")
    (repo / "a").write_text("base\n")
    git("add", "a")
    git("commit", "-q", "-m", "main")
    main = git("rev-parse", "HEAD")
    tree = git("rev-parse", "HEAD^{tree}")

    def commit(message, *parents):
        args = ["commit-tree", tree]
        for parent in parents:
            args += ["-p", parent]
        return git(*args, stdin=message)

    def pr(*messages, base=main):
        head = base
        for message in messages:
            head = commit(message, head)
        return head

    def row(name, want_pass, base, head, event="pull_request", title="clean title", says=(), cwd=repo):
        marker = root / "pwned"
        run_env = dict(env, EVENT=event, BASE=base, HEAD_SHA=head, TITLE=title if event == "pull_request" else "")
        result = subprocess.run(["bash", "-c", script], cwd=cwd, env=run_env, capture_output=True, text=True)
        log = result.stdout + result.stderr
        problems = []
        if (result.returncode == 0) != want_pass:
            problems.append(f"want {'pass' if want_pass else 'refusal'}, exit {result.returncode}")
        if not want_pass and "::error::" not in log:
            problems.append("a refusal must name itself with ::error::")
        for text in says:
            if text not in log:
                problems.append(f"log lacks {text!r}")
        if marker.exists():
            problems.append("the title was executed")
            marker.unlink()
        check(f"directive-{name}", not problems, "\n".join(problems) + "\n" + log)

    clean = pr("first change\n\nbody\n", "second change\n")
    row("pr-clean", True, main, clean, says=("in 2 commit(s)",))
    for directive in DIRECTIVES:
        mixed = directive.upper() if directive != "[no ci]" else "[No Ci]"
        for label, text in (("lower", directive), ("mixed", mixed)):
            head = pr("first\n", f"fix: the thing {text}\n")
            row(f"pr-head-{directive.strip('[]').replace(' ', '-')}-{label}", False, main, head, says=(head,))
            row(f"title-{directive.strip('[]').replace(' ', '-')}-{label}", False, main, clean, title=f"docs: {text}",
                says=("the PR title",))
    for label, trailer in (("spaced", "skip-checks: true"), ("unspaced", "skip-checks:true"),
                           ("mixed", "Skip-Checks: TRUE")):
        head = pr(f"subject\n\nbody\n\n{trailer}\n")
        row(f"pr-trailer-{label}", False, main, head, says=(head,))
    earlier = pr("one [skip ci]\n")
    row("pr-earlier-commit", False, main, pr("two\n", "three\n", base=earlier), says=(earlier,))
    side = commit("side work\n\n[ci skip]\n", main)
    second_parent = commit("Merge side into topic\n", pr("topic\n"), side)
    row("pr-second-parent-commit", False, main, second_parent, says=(side,))
    row("pr-message-boundaries", True, main, pr("ends with [skip\n", "ci] starts the next\n"))
    row("pr-directive-split-across-lines", True, main, pr("[skip\nci]\n"))
    row("title-metacharacters-are-data", True, main, clean,
        title=f"$(touch {root}/pwned); `touch {root}/pwned` \"' \\ $HOME")
    row("title-metacharacters-with-directive", False, main, clean,
        title=f"$(touch {root}/pwned) [skip ci]", says=("the PR title",))

    # The queue: the entry's merge commit over main (or over the entry ahead).
    entry = pr("feature\n")
    row("queue-clean", True, main, commit("Merge #1\n", main, entry), event="merge_group", says=("in 2 commit(s)",))
    queue_msg = commit("Merge #1 [skip ci]\n", main, entry)
    row("queue-merge-message", False, main, queue_msg, event="merge_group", says=(queue_msg,))
    title_ignored = commit("Merge #1\n", main, entry)
    row("queue-ignores-title-env", True, main, title_ignored, event="merge_group", title="[skip ci]")
    bad_entry = pr("bad [skip actions]\n")
    queue_a = commit("Merge #1\n", main, bad_entry)
    queue_b = commit("Merge #2\n", queue_a, pr("good\n"))
    row("queue-stacked-base-is-entry-ahead", True, queue_a, queue_b, event="merge_group", says=("in 2 commit(s)",))
    row("queue-stacked-older-base-rescans", False, main, queue_b, event="merge_group", says=(bad_entry,))
    rebuilt = commit("Merge #2\n", main, pr("good\n"))
    row("queue-rebuilt-without-ejected-entry", True, main, rebuilt, event="merge_group")
    row("queue-second-parent-commit", False, main, commit("Merge #3\n", main, second_parent), event="merge_group",
        says=(side,))
    row("queue-base-not-ancestor", False, pr("unrelated\n"), queue_b, event="merge_group", says=("not an ancestor",))

    # Unreadable or incomplete history fails closed.
    row("empty-base", False, "", clean, says=("no base or head",))
    row("empty-head", False, main, "", says=("no base or head",))
    row("unknown-base", False, "0" * 40, clean, says=("is not a commit",))
    row("unknown-head", False, main, "f" * 40, event="merge_group", says=("is not a commit",))
    row("push-event", False, main, clean, event="push", says=("no directive scan",))
    # Both endpoints present, the history behind the base cut off.
    deep_base = commit("deep base\n", commit("deep root\n"))
    git("update-ref", "refs/heads/topic", pr("a\n", "b\n", "c\n", base=deep_base))
    shallow = root / "shallow"
    subprocess.run(["git", "clone", "-q", "--depth=4", "--branch=topic", f"file://{repo}", str(shallow)],
                   env=env, check=True, capture_output=True)
    head = git("rev-parse", "topic")
    row("shallow-checkout", False, deep_base, head, cwd=shallow, says=("shallow checkout",))
    row("not-a-repository", False, main, head, cwd=root / "bin", says=("shallow checkout",))


EMBED = "      - name: Embed this commit's Firecracker guest (self-hosted only)\n"
BUILD = "      - name: Build this commit's Firecracker guest image (self-hosted only)\n"
GUEST_GUARD = "runner.environment == 'self-hosted'"
FC_LIVE_STEP = """      - name: test (firecracker live tier, self-hosted only)
        if: runner.environment == 'self-hosted'
        env:
          PROXENOS_LIVE_FIRECRACKER_TESTS: "1"
          PROXENOS_REQUIRE_LIVE_SANDBOX: "1"
        run: |
          set -euo pipefail
          if [ ! -r /dev/kvm ] || [ ! -w /dev/kvm ]; then
            echo "::error::/dev/kvm is not read-write on this runner: the live micro-VM tier cannot run."
            exit 1
          fi
          archive="${PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE:?the embed step did not run}"
          [ -s "$archive" ] || { echo "::error::guest archive missing or empty: $archive"; exit 1; }
          [ -x "${PROXENOS_FIRECRACKER_BINARY:?}" ] || { echo "::error::VMM not executable: $PROXENOS_FIRECRACKER_BINARY"; exit 1; }
          dir="${RUNNER_TEMP}/fc-guest"
          mkdir -p "$dir"
          trap 'rm -rf "$dir"' EXIT
          zstd -dc "$archive" | tar -C "$dir" -xf - vmlinux rootdisk.ext4
          export PROXENOS_FIRECRACKER_GUEST_KERNEL="$dir/vmlinux"
          export PROXENOS_FIRECRACKER_GUEST_ROOTDISK="$dir/rootdisk.ext4"
          sha256sum "$PROXENOS_FIRECRACKER_BINARY" "$PROXENOS_FIRECRACKER_GUEST_KERNEL" "$PROXENOS_FIRECRACKER_GUEST_ROOTDISK"
          cargo nextest run --workspace --exclude proxenos-factor --exclude proxenos-piv-card --profile ci --features proxenos-prover/smt -E 'package(proxenos-sandbox) & test(/^firecracker::live_/)'"""
PREBUILT_SET = re.compile(r"PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE(=|: )")
REQUIRE_SET = re.compile(r"PROXENOS_REQUIRE_FIRECRACKER_TIER(=|: )")
UNPACK_DIR_SET = re.compile(r"PROXENOS_TEST_FC_GUEST_DIR(=|: )")


def steps_of(block):
    starts = [m.start() for m in re.finditer(r"^      - ", block, re.M)]
    return [block[a:b] for a, b in zip(starts, starts[1:] + [len(block)])]


def code(text):
    """The text without its YAML/shell comment lines."""
    return "\n".join(line for line in text.splitlines() if not line.lstrip().startswith("#"))


def runs_cargo(step_text):
    if "\n        run:" not in step_text:
        return False
    return re.search(r"(^|[\s;&|(])cargo\s", code(step_text.split("\n        run:", 1)[1])) is not None


def firecracker_embed_rows(text, all_jobs, root):
    """The self-hosted linux lane embeds this commit's Firecracker guest in
    proxd and requires the tier; hosted embeds nothing. The env is set before
    any cargo step (a step without it would rebuild proxenos-sandbox's
    dependents), only on the guests, and only by the embed step. The archive
    sits at a content-addressed path that an unchanged guest leaves alone,
    since build.rs reruns on the file's mtime as well as the variable."""
    linux = all_jobs["linux"]
    steps = steps_of(linux)
    index = {marker: next((i for i, st in enumerate(steps) if st.startswith(marker)), None)
             for marker in (BUILD, EMBED)}
    if None in index.values():
        check("linux-fc-embed-steps-exist", False, f"missing: {[m.strip() for m, i in index.items() if i is None]}")
        return
    embed, build = steps[index[EMBED]], steps[index[BUILD]]
    for label, found in (("build", build), ("embed", embed)):
        guard = re.search(r"^        if: (.*)$", found, re.M)
        check(f"linux-fc-{label}-self-hosted", guard is not None and guard.group(1) == GUEST_GUARD,
              guard.group(1) if guard else "no if:")
    first_cargo = next((i for i, st in enumerate(steps) if runs_cargo(st)), None)
    check("linux-fc-embed-before-first-cargo-step",
          first_cargo is not None and index[BUILD] < index[EMBED] < first_cargo,
          f"build {index[BUILD]}, embed {index[EMBED]}, first cargo step {first_cargo}: "
          f"{steps[first_cargo].splitlines()[0] if first_cargo is not None else None}")
    # PREBUILT is also set by the bundle producers, so its scope is the
    # workflow-level env plus the linux job; REQUIRE's is the whole file.
    header = text.split("\njobs:\n", 1)[0]
    for label, pattern, scope in (("prebuilt", PREBUILT_SET, header + "\n" + linux),
                                  ("require", REQUIRE_SET, text),
                                  ("unpack-dir", UNPACK_DIR_SET, text)):
        everywhere = pattern.findall(code(scope))
        here = pattern.findall(code(embed))
        check(f"linux-fc-{label}-set-only-by-the-embed-step", len(here) == 1 and len(everywhere) == 1,
              f"{len(here)} in the embed step, {len(everywhere)} in scope")

    # Execute the step: a stub VMM fetch, a fake download, a persistent tool cache.
    if "        run: |\n" not in embed:
        check("linux-fc-embed-runs-a-script", False, embed[:400])
        return
    script = run_script(embed)
    work = root / "fc-embed"
    stub = work / "repo" / "assets" / "firecracker-vmm" / "fetch.sh"
    stub.parent.mkdir(parents=True)
    stub.write_text('#!/usr/bin/env bash\nset -eu\nmkdir -p "$1"\nprintf vmm >"$1/firecracker"\n')
    stub.chmod(0o755)
    temp, tools, genv, tmp = work / "runner-temp", work / "tool-cache", work / "github-env", work / "tmp"
    tmp.mkdir()
    cache = tools / "proxenos-fc-guest"

    def embed_run(archive):
        download = temp / "fc-guest" / "proxenos-firecracker-guest.tar.zst"
        download.parent.mkdir(parents=True, exist_ok=True)
        if archive is not None:
            download.write_bytes(archive)
        genv.write_text("")
        env = dict(os.environ, RUNNER_TEMP=str(temp), RUNNER_TOOL_CACHE=str(tools), GITHUB_ENV=str(genv),
                   TMPDIR=str(tmp))
        result = subprocess.run(["bash", "-c", script], cwd=work / "repo", env=env, capture_output=True, text=True)
        exported = dict(line.split("=", 1) for line in genv.read_text().splitlines() if "=" in line)
        return result, exported

    def sha(data):
        return subprocess.run(["sha256sum"], input=data, capture_output=True, check=True).stdout.split()[0].decode()

    # A script that stops early leaves no cache or no file: a FAIL row, never a traceback.
    def listing():
        return sorted(p.name for p in cache.iterdir()) if cache.is_dir() else []

    def holds(path, data):
        return path.is_file() and path.read_bytes() == data

    # A copy the fixture left in /tmp before CI moved it to the runner's disk
    # is a leftover; another uid's names, and other files, stay.
    uid = os.getuid()
    stale = [tmp / f"proxenos-test-fc-guest-u{uid}", tmp / f"proxenos-test-fc-guest-u{uid}-abc",
             tmp / f"proxenos-test-fc-guest-u{uid}.lock"]
    kept = [tmp / f"proxenos-test-fc-guest-u{uid}0", tmp / "unrelated"]
    for path in stale[:2] + kept[:1]:
        (path / "firecracker-guest").mkdir(parents=True)
    stale[2].write_text("")
    kept[1].write_text("")
    a, b = b"guest archive A\n", b"guest archive B\n"
    path_a, path_b = cache / f"{sha(a)}.tar.zst", cache / f"{sha(b)}.tar.zst"
    result, exported = embed_run(a)
    log = result.stdout + result.stderr
    check("fc-embed-content-addressed-path", result.returncode == 0
          and exported.get("PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE") == str(path_a)
          and holds(path_a, a), f"exit {result.returncode}, exports {exported}\n{log}")
    check("fc-embed-clears-this-uids-tmp-copies", result.returncode == 0
          and not any(path.exists() for path in stale) and all(path.exists() for path in kept),
          f"left {[p.name for p in stale if p.exists()]}, lost {[p.name for p in kept if not p.exists()]}")
    check("fc-embed-exports-vmm-and-require", exported.get("PROXENOS_FIRECRACKER_BINARY") ==
          str(temp / "fc-vmm" / "firecracker") and exported.get("PROXENOS_REQUIRE_FIRECRACKER_TIER") == "1",
          repr(exported))
    old = 1_000_000_000
    if path_a.exists():  # absent: the row above failed, and this one fails too
        os.utime(path_a, (old, old))
    result, exported = embed_run(a)
    check("fc-embed-same-guest-keeps-path-and-mtime", result.returncode == 0
          and exported.get("PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE") == str(path_a)
          and path_a.exists() and int(path_a.stat().st_mtime) == old,
          f"exit {result.returncode}, mtime {path_a.stat().st_mtime if path_a.exists() else None}, "
          f"exports {exported}\n{result.stdout}{result.stderr}")
    # The fixture's shared unpack sits beside the archive cache, on the
    # runner's disk, where the archive eviction cannot reach it.
    unpack_dir = tools / "proxenos-fc-guest-unpacked"
    (unpack_dir / "proxenos-test-fc-guest-u1").mkdir(parents=True, exist_ok=True)
    result, exported = embed_run(b)
    check("fc-embed-unpack-dir-beside-the-cache", result.returncode == 0
          and exported.get("PROXENOS_TEST_FC_GUEST_DIR") == str(unpack_dir)
          and (unpack_dir / "proxenos-test-fc-guest-u1").is_dir(),
          f"exit {result.returncode}, exports {exported}\n{result.stdout}{result.stderr}")
    check("fc-embed-new-guest-new-path-evicts-the-old", result.returncode == 0
          and exported.get("PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE") == str(path_b)
          and listing() == [path_b.name],
          f"exit {result.returncode}, cache {listing()}\n{result.stdout}{result.stderr}")
    cache.mkdir(parents=True, exist_ok=True)
    path_a.write_bytes(b"truncated")
    result, exported = embed_run(a)
    check("fc-embed-corrupt-cached-copy-replaced", result.returncode == 0 and holds(path_a, a)
          and listing() == [path_a.name], f"exit {result.returncode}, cache {listing()}\n{result.stdout}{result.stderr}")
    for label, archive in (("missing", None), ("empty", b"")):
        download = temp / "fc-guest" / "proxenos-firecracker-guest.tar.zst"
        download.unlink(missing_ok=True)
        result, exported = embed_run(archive)
        check(f"fc-embed-{label}-download-refused", result.returncode != 0 and not exported
              and "::error::" in result.stdout + result.stderr,
              f"exit {result.returncode}, exports {exported}\n{result.stdout}{result.stderr}")


# Every proxd-bundle producer, in every workflow that packages one, and how
# many package steps each holds. A producer that stops requiring SPDX ships the
# lockfile fallback silently (scripts/check-bundle-sbom.sh says why).
BUNDLE_PRODUCERS = {".github/workflows/ci.yml": 3, ".github/workflows/branch-bundles.yml": 3,
                    ".github/workflows/release.yml": 2}
SBOM_JOB = "bundle-sbom"
SBOM_INSTALL = "cargo install --locked cargo-sbom --version 0.10.0\n"
SBOM_FETCH = "- name: Fetch this commit's SBOM (made by bundle-sbom, which holds no id-token)\n"
SBOM_PACKAGE = "PROXENOS_REQUIRE_SPDX_SBOM=1 scripts/package-proxd-bundle.sh \\\n"
SBOM_INPUT = '--sbom "${RUNNER_TEMP}/bundle-sbom/cargo-sbom.spdx.json" \\\n'
SBOM_CHECK = 'scripts/check-bundle-sbom.sh "$bundle"\n'
# A cargo TOOL built from crates.io outside the workspace's own locked,
# cargo-deny'd graph. None may be installed or run where an OIDC token can be
# requested: a compromised crate could sign provenance as this repo. This row
# sees cargo tools only. ci.yml's attesting jobs still compile the workspace's
# Cargo.lock graph (the attested artifact): future/0226.
ID_TOKEN = re.compile(r"^\s*id-token:\s*write\b", re.M)
CRATES_IO_TOOL = re.compile(r"cargo install|cargo sbom|cargo binstall|cargo-binstall")


def sbom_rows():
    for path, count in BUNDLE_PRODUCERS.items():
        text = Path(path).read_text()
        stem = Path(path).stem
        workflow_jobs = jobs(text)
        top = text.split("\njobs:\n", 1)[0]
        check(f"sbom-{stem}-no-workflow-id-token", not ID_TOKEN.search(code(top)))
        for name, block in workflow_jobs.items():
            if ID_TOKEN.search(code(block)):
                hit = CRATES_IO_TOOL.search(code(block))
                check(f"sbom-{stem}-{name}-id-token-no-cargo-tool-install", hit is None,
                      f"`{hit.group(0) if hit else ''}` in a job that holds id-token")
        sbom = workflow_jobs.get(SBOM_JOB, "")
        check(f"sbom-{stem}-sbom-job-read-only", sbom != "" and not ID_TOKEN.search(code(sbom))
              and "write" not in job_permissions(sbom)
              and SBOM_INSTALL in [line.strip() + "\n" for line in sbom.splitlines()],
              sbom[:600])
        calls = [m.start() for m in re.finditer(r"scripts/package-proxd-bundle\.sh", text)
                 if not text[text.rindex("\n", 0, m.start()) + 1:m.start()].lstrip().startswith("#")]
        check(f"sbom-{stem}-package-count", len(calls) == count,
              f"{len(calls)} package-proxd-bundle.sh calls, table says {count}")
        for n, at in enumerate(calls, 1):
            start = text.rindex("        run: |\n", 0, at)
            end = text.find("\n      - ", at)
            block = text[start:end if end != -1 else len(text)]
            lines = [line.strip() + "\n" for line in block.splitlines()]
            order = [next((i for i, line in enumerate(lines) if line == want), -1)
                     for want in (SBOM_PACKAGE, SBOM_INPUT, SBOM_CHECK)]
            owner = next(name for name, job in workflow_jobs.items() if block in job)
            owner_block = workflow_jobs[owner]
            check(f"sbom-{stem}-{n}-fetch-require-input-check",
                  -1 not in order and order == sorted(order)
                  and SBOM_JOB in needs_of(owner_block)
                  and SBOM_FETCH in [line.strip() + "\n" for line in owner_block.splitlines()]
                  and owner_block.index(SBOM_FETCH.strip()) < owner_block.index(SBOM_PACKAGE.strip()),
                  f"{owner}: needs {needs_of(owner_block)}\n{block[:600]}")
    result = subprocess.run(["bash", "scripts/check-bundle-sbom.sh", "--test"],
                            capture_output=True, text=True)
    check("sbom-check-self-test", result.returncode == 0 and "FAIL" not in result.stdout,
          result.stdout + result.stderr)


def job_permissions(block):
    match = re.search(r"^    permissions:\n((?:      .*\n)*)", block, flags=re.M)
    return match.group(1) if match else ""


RELEASE_WORKFLOW = Path(".github/workflows/release.yml")
TAURI_CONF = Path("app/src-tauri/tauri.conf.json")
# release.yml's signing jobs, each with the secrets that it alone may name (the updater
# key is the first two's): environment secrets of `desktop-release` (tags from v0.32
# on, operator review; rr-w1-2, rr-1039-tagrule-2), never repo secrets.
UPDATER_KEY = {"TAURI_SIGNING_PRIVATE_KEY", "TAURI_SIGNING_PRIVATE_KEY_PASSWORD"}
SIGNING_SECRETS = {
    "release": {"APPLE_CERTIFICATE_P12_BASE64", "APPLE_CERTIFICATE_PASSWORD", "KEYCHAIN_PASSWORD",
                "APPLE_SIGNING_IDENTITY", "APPLE_ID", "APPLE_APP_SPECIFIC_PASSWORD", "APPLE_TEAM_ID"} | UPDATER_KEY,
    "sign-appimage": UPDATER_KEY,
    "sign-windows": {"AZURE_CLIENT_ID", "AZURE_TENANT_ID"},
}
# Written out: taken from the table above, CodeQL reads a job's name in a row's text as a secret.
SIGNING_JOBS = {"release", "sign-appimage", "sign-windows"}


def names_signing_secret(text):
    return any(re.search(rf"secrets\.{name}\b", text) for names in SIGNING_SECRETS.values() for name in names)


def release_rows():
    """release.yml's release path: the signing secrets are read only in
    `desktop-release` jobs, which cannot write the Release; ONE secret-less
    job writes it, as a draft; every updater signature binds its version and
    the app requires that binding (owed t13/60)."""
    text = RELEASE_WORKFLOW.read_text()
    release_jobs = jobs(text)
    on_block = re.search(r"^on:\n((?:[ #].*\n|\n)*)", text, flags=re.M)
    triggers = [line for line in (on_block.group(1) if on_block else "").splitlines()
                if line.strip() and not line.lstrip().startswith("#")]
    check("release-triggers-tag-push-only", triggers == ["  push:", '    tags: ["v*"]'],
          "\n".join(triggers))
    secret_jobs = {name for name, block in release_jobs.items() if names_signing_secret(block)}
    check("release-signing-jobs-found", secret_jobs == SIGNING_JOBS, f"jobs naming a secret: {sorted(secret_jobs)}")
    check("release-no-secret-outside-jobs", not names_signing_secret(text.split("\njobs:\n", 1)[0]))
    for name, block in release_jobs.items():
        env = job_key(block, "environment")
        want = "desktop-release" if name in secret_jobs else None
        check(f"release-environment-{name}", env == want, f"environment: {env!r}, want {want!r}")
        named = set(re.findall(r"\bsecrets\.(\w+)", code(block)))
        check(f"release-secrets-{name}", named == SIGNING_SECRETS.get(name, set()), f"names {sorted(named)}")
    lists = {name: sorted(needs_of(release_jobs[name])) for name in sorted(SIGNING_JOBS)}
    check("release-signing-jobs-wait-for-the-same-jobs", len({tuple(needs) for needs in lists.values()}) == 1,
          json.dumps(lists))
    tokens = {name for name, block in release_jobs.items() if ID_TOKEN.search(code(block))}
    check("release-id-token-jobs", tokens == {"attest", "sign-windows"}, f"id-token: write in {sorted(tokens)}")
    check("release-workflow-permissions-read",
          re.search(r"^permissions:\n  contents: read\n(?!  )", text, flags=re.M) is not None)
    writers = {name for name, block in release_jobs.items()
               if re.search(r"^      contents: write$", job_permissions(block), flags=re.M)}
    check("release-one-writer-holds-no-secret", writers == {"updater-manifest"} and not writers & secret_jobs,
          f"contents:write in {sorted(writers)}")
    check("release-appimage-permissions",
          job_permissions(release_jobs["appimage-linux"]) == "      contents: read\n",
          job_permissions(release_jobs["appimage-linux"]))
    check("release-macos-permissions-default", job_permissions(release_jobs["release"]) == "")
    uploads = [name for name, block in release_jobs.items()
               for _ in re.finditer(r"uses: softprops/action-gh-release@", block)]
    manifest = release_jobs["updater-manifest"]
    check("release-one-draft-write",
          uploads == ["updater-manifest"]
          and re.search(r"^          draft: true$", manifest, flags=re.M) is not None
          and set(needs_of(manifest)) >= SIGNING_JOBS | {"attest"},
          f"release writes in {uploads}; needs {needs_of(manifest)}")
    signs = []
    for path in sorted(Path(".github/workflows").glob("*.yml")) + sorted(Path("scripts").rglob("*.sh")):
        body = path.read_text()
        for match in re.finditer(r"signer sign", body):
            end = match.end()
            while True:  # the command runs on through backslash-continued lines
                newline = body.find("\n", end)
                if newline == -1 or not body[:newline].rstrip().endswith("\\"):
                    break
                end = newline + 1
            command = body[match.start():newline if newline != -1 else len(body)]
            signs.append((path, command))
    check("release-signer-sign-sites-found", len(signs) >= 2, f"{len(signs)} site(s)")
    for path, command in signs:
        check(f"release-signer-sign-binds-version {path}", "--app-version" in command, command)
    # #819 f9: the signed version (--app-version) and the announced one
    # (latest.json, tag-policy) must come from one expression, or a change to
    # one copy makes every client refuse the update (SignedVersionMismatch).
    version_reads = [(path, line.strip()) for path in (RELEASE_WORKFLOW, Path("scripts/build-app-appimage-linux.sh"))
                     for line in path.read_text().splitlines() if re.match(r"\s*VERSION=", line)]
    same = re.compile(r"""VERSION="\$\(grep -m1 '\^version = ' (?:Cargo\.toml|"\$\{REPO_ROOT\}/Cargo\.toml") \| cut -d'"' -f2\)"$""")
    check("release-version-reads-one-expression",
          len(version_reads) == 4 and all(same.fullmatch(line) for _, line in version_reads),
          "\n".join(f"{path}: {line}" for path, line in version_reads))
    # ...and the signed and announced versions are that variable (#819 d5):
    # every --app-version argument and latest.json's --arg v.
    app_versions = [m.group(1) for path in (RELEASE_WORKFLOW, Path("scripts/build-app-appimage-linux.sh"))
                    for line in path.read_text().splitlines() if not line.lstrip().startswith("#")
                    for m in re.finditer(r"--app-version (\S+)", line)]
    announced = re.findall(r"--arg v (\S+)", RELEASE_WORKFLOW.read_text())
    check("release-signed-and-announced-version-is-VERSION",
          len(app_versions) == 2 and set(app_versions) <= {'"$VERSION"', '"${VERSION}"'}
          and announced == ['"$VERSION"'],
          f"--app-version args: {app_versions}; --arg v: {announced}")
    updater = json.loads(TAURI_CONF.read_text())["plugins"]["updater"]
    check("release-app-requires-signed-version",
          updater.get("requireSignedVersion") is True and "allowDowngrades" not in updater, json.dumps(updater))


def windows_rows(root):
    """release.yml's Windows files hang on one word (owed t9/05): tag-policy's step
    takes the three words, refuses anything else, and refuses `test` on a production
    tag. sign-windows builds nothing. It and package-windows check the signatures in
    the same words, once for each of `test` and `ship`, with the mode written in."""
    release_jobs = jobs(RELEASE_WORKFLOW.read_text())
    script = run_script(step(release_jobs["tag-policy"], "- name: Read the word on Windows"))
    work = root / "windows-word"
    (work / ".github").mkdir(parents=True)
    word_file = work / ".github" / "release-windows.txt"

    def row(name, held, tag, want):
        word_file.unlink(missing_ok=True)
        if held is not None:
            word_file.write_text(held)
        output = work / "output"
        output.write_text("")
        result = subprocess.run(["bash", "-c", script], cwd=work, capture_output=True, text=True,
                                env=dict(git_env(root), GITHUB_REF_NAME=tag, GITHUB_OUTPUT=str(output)))
        got = output.read_text()
        check(f"windows-word {name}", got == (f"word={want}\n" if want else "")
              and (result.returncode == 0) == bool(want), f"exit {result.returncode}, output {got!r}\n{result.stderr}")

    row("leave-out on a production tag passes", "leave-out\n", "v1.2.3", "leave-out")
    row("ship on a production tag passes", "ship\n", "v1.2.3", "ship")
    row("ship on a pre-release tag passes", "ship\n", "v1.2.3-rc.1", "ship")
    row("test on a pre-release tag passes", "test\n", "v1.2.3-rc.1", "test")
    row("test on a production tag fails", "test\n", "v1.2.3", None)
    row("a fourth word fails", "yes\n", "v1.2.3-rc.1", None)
    row("a word in capitals fails", "Ship\n", "v1.2.3-rc.1", None)
    row("two words fail", "ship\ntest\n", "v1.2.3-rc.1", None)
    row("an empty file fails", "", "v1.2.3-rc.1", None)
    row("a missing file fails", None, "v1.2.3-rc.1", None)
    row("this tree's own word passes on a pre-release tag", Path(".github/release-windows.txt").read_text(),
        "v1.2.3-rc.1", Path(".github/release-windows.txt").read_text().strip())
    sign, package = release_jobs["sign-windows"], release_jobs["package-windows"]
    check("sign-windows-builds-nothing", "cargo" not in code(sign))
    for mode in ("ship", "test"):
        marker = f"- name: Check the four signatures ({mode})"
        there = marker in sign and marker in package
        first = step(sign, marker) if there else ""
        second = step(package, marker) if there else ""
        check(f"windows-signatures-checked-twice-{mode}",
              there and '\\shipped" ' in second and first == second.replace("\\shipped", "\\programs")
              and f"-Mode {mode} `" in first
              and f"if: needs.tag-policy.outputs.windows == '{mode}'" in first, first)


def local_build_rows():
    """scripts/build-app-dmg-macos.sh, the local tester build (owed t13/99):
    the package manager is reached only by six known lines, so a new way of
    reaching it fails a row until a reviewed change updates this table; the
    bun version is refused before any of them runs; and a failed install
    stops the build. Lines are compared stripped; comments are not read. An
    output line (echo/printf with no chaining) is never a package-manager
    line."""
    path = Path("scripts/build-app-dmg-macos.sh")
    lines = [line.strip() for line in path.read_text().splitlines()
             if line.strip() and not line.lstrip().startswith("#")]

    def output(line):
        # Chaining is read outside quotes; a command or process substitution runs
        # wherever it sits, so it is refused anywhere in the line.
        bare = re.sub(r"'[^']*'", "", re.sub(r'"(?:[^"\\]|\\.)*"', "", line))
        return (line.startswith(("echo ", "printf ")) and not re.search(r"&&|\|\||;|\||(?<![>&])&(?![&>])|\\$", bare)
                and not re.search(r"\$\(|`|<\(|>\(", line))

    # A line that reaches a package manager: bun or bunx by any spelling (a path,
    # quotes, `$BUN`, `.bun-version`; not "bundle"), another package manager, or a
    # package-manager verb standing as its own word (so `$PM install` is one too).
    pm = re.compile(r"(?i)(?<![a-z])bunx?(?![a-z])|\b(?:npm|npx|pnpm|yarn)\b"
                    r"|(?<![\w./-])(?:install|add|update|upgrade|remove|dlx|i|a|x)(?![\w./-])")
    install = re.compile(r"(?<![\w./-])(?:install|add|i|a)(?![\w./-])")
    pin = 'BUN_PIN="$(tr -d \'[:space:]\' < "${REPO_ROOT}/.bun-version")"'
    have = 'BUN_HAVE="$(bun --version 2>/dev/null || true)"'
    test = 'if [[ "${BUN_HAVE}" != "${BUN_PIN}" ]]; then'
    frozen = '( cd "${REPO_ROOT}/app" && bun install --frozen-lockfile ) || {'
    build = '( cd "${REPO_ROOT}/app" && bun tauri build --features desktop --bundles app --config "${TAURI_CFG}" )'
    checked = '"${REPO_ROOT}/scripts/install-bun.sh" "${CHECKED_DIR}"'
    known = (pin, have, test, checked, frozen, build)

    def arm_stops(i, close):
        # After the line at i: output lines only, then `exit 1`, then the arm's close.
        k = i + 1
        while k < len(lines) and output(lines[k]):
            k += 1
        return lines[k:k + 2] == ["exit 1", close]

    pm_lines = [i for i, line in enumerate(lines) if not output(line) and pm.search(line)]
    gate = lines.index(test) if lines.count(test) == 1 else None
    check("local-dmg-refuses-an-unpinned-bun-before-any-bun-step",
          gate is not None and arm_stops(gate, "fi")
          and pin in lines[:gate] and have in lines[:gate]
          and all(lines[i] in (pin, have) for i in pm_lines if i < gate),
          "\n".join(lines[i] for i in pm_lines))
    check("local-dmg-reaches-the-package-manager-only-by-its-known-lines",
          bool(pm_lines) and all(lines[i] in known for i in pm_lines),
          "\n".join(lines[i] for i in pm_lines if lines[i] not in known))
    installs = [i for i in pm_lines if install.search(lines[i])]
    check("local-dmg-a-failed-install-stops-the-build",
          bool(installs) and all(lines[i].endswith("|| {") and arm_stops(i, "}") for i in installs),
          "\n".join("\n".join(lines[i:i + 4]) for i in installs))


def tag_policy_rows(root):
    """release.yml's tag-policy job (operator ruling rr-release-env-1 Q1): it
    holds no secret, every signing job needs it, and its step, run as written
    against a fixture origin, passes a production tag only on main's history,
    passes any well-formed pre-release tag, and fails every other shape. Every
    other job waits for it, and every build for the job `advisories` too."""
    release_jobs = jobs(RELEASE_WORKFLOW.read_text())
    policy = release_jobs.get("tag-policy", "")
    check("tag-policy-holds-no-secret",
          bool(policy) and not names_signing_secret(policy) and "secrets." not in policy
          and job_key(policy, "environment") is None and job_permissions(policy) == "      contents: read\n",
          policy[:400])
    for name in sorted(SIGNING_JOBS):
        check(f"tag-policy-gates-{name}", "tag-policy" in needs_of(release_jobs[name]),
              f"needs {needs_of(release_jobs[name])}")

    def reaches(name, gate, seen=()):
        deps = needs_of(release_jobs.get(name, ""))
        return gate in deps or any(reaches(d, gate, seen + (name,)) for d in deps if d not in seen)

    # The advisory check (owed t9/181) waits on the tag policy alone; the rest waits on both.
    for gate, before in (("tag-policy", {"tag-policy"}), ("advisories", {"tag-policy", "advisories"})):
        unreached = [name for name in release_jobs if name not in before and not reaches(name, gate)]
        check(f"{gate}-gates-every-job", gate in release_jobs and not unreached, f"no path to {gate}: {unreached}")
    script = run_script(step(policy, "- name: Check the tag against the release policy"))
    env = git_env(root)
    origin, work = root / "tag-origin", root / "tag-work"

    def git(cwd, *args):
        return subprocess.run(["git", "-C", str(cwd), *args], env=env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def commit(version, message):
        (origin / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{version}"\n')
        (origin / "log").write_text(message + "\n")
        git(origin, "add", "Cargo.toml", "log"); git(origin, "commit", "-q", "-m", message)
        return git(origin, "rev-parse", "HEAD")

    # main: two commits at 1.2.3. Off main: a 1.2.3 commit, beta-2's rc.1
    # commit, and a dotted pre-release commit, each branched off main's first.
    origin.mkdir()
    git(origin, "init", "-q", "-b", "main")
    old_main = commit("1.2.3", "one")
    main = commit("1.2.3", "two")
    off_main = {}
    for branch, version in (("side", "1.2.3"), ("release-readiness/beta-2", "1.2.3-rc.1"),
                            ("dotted", "1.2.3-beta.2.x-y")):
        git(origin, "checkout", "-q", "-b", branch, old_main)
        off_main[version] = commit(version, branch)
    git(origin, "checkout", "-q", "main")
    subprocess.run(["git", "clone", "-q", str(origin), str(work)], env=env, check=True, capture_output=True)

    def row(name, tag, sha, want_pass, says):
        git(work, "checkout", "-q", "--detach", sha)  # CI checks out the tagged commit
        result = subprocess.run(["bash", "-c", script], cwd=work, capture_output=True, text=True,
                                env=dict(env, GITHUB_REF_NAME=tag, GITHUB_SHA=sha))
        out = result.stdout + result.stderr
        check(f"tag-policy {name}", (result.returncode == 0) == want_pass and says in out,
              f"exit {result.returncode}\n{out}")

    beta, side = off_main["1.2.3-rc.1"], off_main["1.2.3"]
    row("production tag on main's tip passes", "v1.2.3", main, True, "is on main")
    row("production tag on main's history passes", "v1.2.3", old_main, True, "is on main")
    row("production tag off main fails", "v1.2.3", side, False, "not on main")
    row("pre-release tag off main passes", "v1.2.3-rc.1", beta, True, "pre-release tag")
    row("pre-release dotted suffix passes", "v1.2.3-beta.2.x-y", off_main["1.2.3-beta.2.x-y"], True,
        "pre-release tag")
    row("production tag not matching Cargo.toml fails", "v1.2.4", main, False, "does not match")
    row("pre-release tag not matching Cargo.toml fails", "v1.2.3-rc.2", beta, False, "does not match")
    row("pre-release tag on a production version fails", "v1.2.3-rc.1", main, False, "does not match")
    row("production tag on a pre-release version fails", "v1.2.3", beta, False, "does not match")
    row("build metadata fails", "v1.2.3+build.5", main, False, "neither")
    row("pre-release with build metadata fails", "v1.2.3-rc.1+b", beta, False, "neither")
    row("empty pre-release fails", "v1.2.3-", main, False, "neither")
    row("two-part version fails", "v1.2", main, False, "neither")
    row("four-part version fails", "v1.2.3.4", main, False, "neither")
    row("other v-word fails", "vendor", main, False, "neither")

# The GitHub-hosted image names the workflows use, exactly: adding one is a
# reviewed edit here. No self-hosted runner may carry one as a label
# (docs/build/ci-runners.md; read 2026-12-11: 7 repository runners, 0
# organization runners, none of the `ubuntu-`, `windows-`, `macos-` form), and
# CI's token cannot read the runner list, so that rule is the operator's.
HOSTED_IMAGES = frozenset({"ubuntu-latest", "ubuntu-22.04", "ubuntu-24.04-arm", "windows-latest", "macos-15", "macos-26"})

def runs_on_problem(name, block, allowed=None):
    """An allow-list: exactly one one-line runs-on, a hosted image name or the job's own LEVERS string."""
    keys = re.findall(r"^\s*runs-on\s*:", block, flags=re.M)
    value = job_key(block, "runs-on")
    if len(keys) != 1 or not value:
        return f"{name}: {len(keys)} runs-on key(s), want exactly one one-line value"
    if value == allowed or value in HOSTED_IMAGES:
        return None
    return f"{name}: runs-on {value!r} is neither a hosted image name nor its guarded lever"


def lever_problems(text):
    """ci.yml: every job's runs-on is a hosted image name or exactly its LEVERS string, and a job
    outside LEVERS holds no expression or variable on its timeout-minutes key's own line."""
    problems = []
    found = jobs(text)
    for name, block in found.items():
        problem = runs_on_problem(name, block, LEVERS.get(name, (None,))[0])
        if problem:
            problems.append(problem)
        timeout = job_key(block, "timeout-minutes") or ""
        if name not in LEVERS and ("vars." in timeout or "${{" in timeout):
            problems.append(f"{name}: timeout-minutes {timeout!r} holds an expression or a variable but the job is "
                            "not in LEVERS")
    for name, (runs_on, timeout) in LEVERS.items():
        block = found.get(name)
        if block is None:
            problems.append(f"{name}: no such job")
            continue
        got = job_key(block, "timeout-minutes")
        if timeout is None and (got is None or "vars." in got or "${{" in got):
            problems.append(f"{name}: timeout-minutes {got!r}, want a constant")
        if timeout is not None and got != timeout:
            problems.append(f"{name}: timeout-minutes {got!r}, want {timeout!r}")
        if "preflight" not in needs_of(block):
            problems.append(f"{name}: needs {needs_of(block)} lacks preflight")
    return problems


# The schedule and dispatch jobs that run on owned hardware today, line for
# line: the lint below passes each only in its own file. Adding one is a
# reviewed edit here.
RUNNER_EXCEPTIONS = {
    "nightly-cache-refresh.yml": {
        "if: vars.LINUX_APP_RUNNER != '' && vars.LINUX_POOL_MEMBERS != ''",
        "if: vars.LINUX_RUNNER != '' && vars.LINUX_POOL_MEMBERS != ''",
        "runs-on: ${{ fromJSON(format('[\"self-hosted\",\"{0}\"]', matrix.member)) }}",
        "if: vars.WINDOWS_RUNNER != ''",
        "runs-on: ${{ fromJSON(vars.WINDOWS_RUNNER || '\"windows-latest\"') }}",
        "if: vars.MACOS_RUNNER != ''",
        "runs-on: ${{ fromJSON(vars.MACOS_RUNNER || '\"macos-15\"') }}",
        '[ "$RUNNER_ENV" = self-hosted ] || fail "runner is $RUNNER_ENV; only a self-hosted runner keeps a '
        'target/ to wipe"',
    },
    "runner-selftest.yml": {"runs-on: [self-hosted, proxenos-ci, macos, arm64]"},
    "runner-selftest-windows.yml": {"runs-on: [self-hosted, proxenos-ci, windows, x64]"},
}
# Each excepted file's trigger block, exactly: an allow-list by text, no YAML
# parse. Its one top-level `on:` key and the lines under it, comment and blank
# lines dropped, must equal the pin, so any added event, list or inline form
# fails, an event GitHub adds later included. Changing a trigger here is a
# reviewed edit, like the lines above.
EXCEPTED_TRIGGERS = {
    "nightly-cache-refresh.yml": 'on:\n  schedule:\n    - cron: "17 14 * * *"\n  workflow_dispatch:',
    "runner-selftest.yml": 'on:\n  workflow_dispatch:\n    inputs:\n      avf:\n'
                           '        description: "Also build, sign, and run the live AVF suites directly"\n'
                           '        type: boolean\n        default: false',
    "runner-selftest-windows.yml": "on:\n  workflow_dispatch:",
}
ON_KEY = re.compile(r"""^['"]?on['"]?\s*:""")


def excepted_file_problems(name, text):
    """An excepted file still holds each excepted line, and its triggers are exactly the pinned block."""
    lines = [line.strip() for line in text.splitlines()]
    problems = [f"{name}: excepted line no longer in the file: {line!r}"
                for line in sorted(RUNNER_EXCEPTIONS[name]) if line not in lines]
    kept = [line.rstrip() for line in text.splitlines() if line.strip() and not line.lstrip().startswith("#")]
    starts = [index for index, line in enumerate(kept) if ON_KEY.match(line)]
    if len(starts) != 1:
        return problems + [f"{name}: {len(starts)} top-level `on:` keys, want exactly 1"]
    end = next((index for index in range(starts[0] + 1, len(kept)) if not kept[index][0].isspace()), len(kept))
    block = "\n".join(kept[starts[0]:end])
    if block != EXCEPTED_TRIGGERS[name]:
        problems.append(f"{name}: triggers are not the pinned schedule/dispatch block:\n{block}")
    return problems


# A runner variable, by dot or bracket, and self-hosted as a runner label (in
# a flow list, a block-list item, or quoted, single or double). Prose such as a
# step's name, and a quoted `== 'self-hosted'` comparison, select no runner.
RUNNER_VARIABLE = re.compile(r"""vars\s*(?:\.\s*\w*RUNNER\b|\[\s*['"]\w*RUNNER['"])""")
SELF_HOSTED_LABEL = re.compile(r"""\[[^\]]*\bself-hosted\b|^-\s*['"]?self-hosted\b""")
QUOTED_SELF_HOSTED = re.compile(r"""(['"])self-hosted\1""")


def names_a_label(line):
    if SELF_HOSTED_LABEL.search(line):
        return True
    return any(not line[:m.start()].rstrip().endswith(("==", "!=")) and
               not line[m.end():].lstrip().startswith(("==", "!="))
               for m in QUOTED_SELF_HOSTED.finditer(line))


def runner_lint(name, text):
    """A line lint, no YAML or trigger parsing: a mistake check, not a security boundary.

    Every `runs-on:` holds, on its own line, a hosted image name, one of
    ci.yml's pinned lever lines (in ci.yml only) or a RUNNER_EXCEPTIONS line;
    any other line naming a runner variable or a self-hosted label fails
    unless it is pinned or excepted. A fork's pull request can edit this
    file, so it stops a maintainer's slip, never an attacker.
    """
    pinned = ({f"runs-on: {runs_on}" for runs_on, _ in LEVERS.values()}
              | {f"timeout-minutes: {timeout}" for _, timeout in LEVERS.values() if timeout}
              if name == WORKFLOW.name else set())
    allowed = pinned | RUNNER_EXCEPTIONS.get(name, set())
    problems = []
    for number, line in enumerate(text.splitlines(), 1):
        stripped = line.strip()
        if stripped.startswith("#") or stripped in allowed:
            continue
        runs_on = re.match(r"(?:-\s*)?runs-on\s*:(.*)$", stripped)
        if runs_on:
            value = runs_on.group(1).strip()
            if not value:
                problems.append(f"{name}:{number}: runs-on with nothing after the colon")
            elif value not in HOSTED_IMAGES:
                problems.append(f"{name}:{number}: runs-on {value!r} is not a hosted image name, a pinned "
                                "lever or an excepted line")
        elif RUNNER_VARIABLE.search(stripped) or names_a_label(stripped):
            problems.append(f"{name}:{number}: names a runner variable or self-hosted label outside a pinned "
                            f"or excepted line: {stripped!r}")
    return problems


def workflow_files(directory):
    """Every file GitHub runs as a workflow: .yml and .yaml alike."""
    return sorted([*directory.glob("*.yml"), *directory.glob("*.yaml")])


def lever_rows(text):
    problems = lever_problems(text)
    check("levers-all-guarded", not problems, "\n".join(problems))
    excepted = [problem for name in sorted(RUNNER_EXCEPTIONS)
                for problem in (excepted_file_problems(name, (WORKFLOW.parent / name).read_text())
                                if (WORKFLOW.parent / name).exists() else [f"{name}: no such workflow"])]
    check("runner-exceptions-current-and-trusted", not excepted, "\n".join(excepted))
    lint = [problem for path in workflow_files(WORKFLOW.parent)
            for problem in runner_lint(path.name, path.read_text())]
    with tempfile.TemporaryDirectory() as temp:
        for name in ("a.yml", "b.yaml", "c.txt"):
            (Path(temp) / name).write_text("")
        got = [path.name for path in workflow_files(Path(temp))]
        check("lever-unit-workflow-files-include-yaml", got == ["a.yml", "b.yaml"], repr(got))
    check("runner-lint-every-workflow", not lint, "\n".join(lint))

    # The checkers on fixture text: the guarded table passes, each way of
    # losing a guard fails.
    def fixture(edit=None, extra=""):
        blocks = {name: {"needs": "[preflight]", "runs-on": runs_on, "timeout-minutes": timeout or "60"}
                  for name, (runs_on, timeout) in LEVERS.items()}
        if edit:
            edit(blocks)
        body = "".join(f"  {name}:\n" + "".join(f"    {key}: {value}\n" for key, value in keys.items())
                       for name, keys in blocks.items())
        return "on:\n  pull_request:\njobs:\n  preflight:\n    runs-on: ubuntu-latest\n" + body + extra

    def unit(name, want_pass, text_):
        problems = lever_problems(text_)
        check(f"lever-unit-{name}", (not problems) == want_pass,
              "\n".join(problems) or "no problem found, want one")

    def unguard(job, key):
        return lambda blocks: blocks[job].update({key: blocks[job][key].replace(f"{SELF_HOSTED_OK} && ", "")})

    unit("guarded-passes", True, fixture())
    for job in LEVERS:
        unit(f"{job}-unguarded-runs-on-fails", False, fixture(unguard(job, "runs-on")))
    for job in ("linux", "linux-app-check", "linux-app-build"):
        unit(f"{job}-unguarded-timeout-fails", False, fixture(unguard(job, "timeout-minutes")))
    unit("negated-guard-fails", False, fixture(lambda b: b["macos"].update(
        {"runs-on": b["macos"]["runs-on"].replace("== 'true'", "!= 'true'")})))
    unit("no-preflight-need-fails", False, fixture(lambda b: b["windows"].update({"needs": "[guest]"})))
    unit("constant-timeout-reading-a-lever-fails", False, fixture(lambda b: b["ios"].update(
        {"timeout-minutes": "${{ vars.IOS_RUNNER && 30 || 45 }}"})))
    # Every runs-on form that is not a hosted image name or the job's own
    # guarded lever fails, however the YAML spells it.
    for label, runs_on in (("lever", "runs-on: ${{ vars.NEW_RUNNER || 'ubuntu-latest' }}"),
                           ("self-hosted-list", "runs-on: [self-hosted, linux]"),
                           ("label-only-list", "runs-on: [proxenos-ci, linux]"),
                           ("block-list", "runs-on:\n      - self-hosted\n      - linux"),
                           ("matrix", "runs-on: ${{ matrix.r }}"),
                           ("group", "runs-on: {group: big}"),
                           ("index-syntax", "runs-on: ${{ vars['LINUX_RUNNER'] || 'ubuntu-latest' }}"),
                           ("folded", "runs-on: >-\n      self-hosted"),
                           ("alias", "runs-on: *sh"),
                           ("quoted-hosted", "runs-on: 'ubuntu-latest'"),
                           ("duplicate-key", "runs-on: ubuntu-latest\n    runs-on: [self-hosted]"),
                           ("none", "steps: []")):
        unit(f"new-{label}-job-fails", False, fixture(extra=f"  new:\n    needs: preflight\n    {runs_on}\n"))
    unit("hosted-job-passes", True, fixture(extra="  new:\n    runs-on: ubuntu-latest\n    timeout-minutes: 30\n"))
    unit("hosted-job-variable-timeout-fails", False, fixture(
        extra="  new:\n    runs-on: ubuntu-latest\n    timeout-minutes: ${{ vars.NEW_TIMEOUT || 30 }}\n"))
    unit("hosted-job-index-syntax-timeout-fails", False, fixture(
        extra="  new:\n    runs-on: ubuntu-latest\n    timeout-minutes: ${{ vars['NEW_TIMEOUT'] || 30 }}\n"))
    unit("hosted-job-matrix-timeout-fails", False, fixture(
        extra="  new:\n    runs-on: ubuntu-latest\n    timeout-minutes: ${{ matrix.minutes }}\n"))
    unit("lever-string-on-another-job-fails", False,
         fixture(extra=f"  new:\n    needs: preflight\n    runs-on: {LEVERS['macos'][0]}\n"))
    # The lint on fixture lines: every runs-on form that is not a hosted image
    # name, a pinned lever or an excepted line fails, in any file.
    def lint_row(label, name, body, want):
        problems = runner_lint(name, body)
        check(f"runner-lint-{label}-{'passes' if want else 'fails'}", (not problems) == want,
              "\n".join(problems) or "no problem found, want one")

    job = "jobs:\n  x:\n"
    for label, lines in (("other-image", "    runs-on: self-hosted"),
                         ("self-hosted-list", "    runs-on: [self-hosted, linux]"),
                         ("label-only-list", "    runs-on: [proxenos-ci, linux]"),
                         ("block-list", "    runs-on:\n      - self-hosted\n      - linux"),
                         ("block-list-label-only", "    runs-on:\n      - proxenos-ci"),
                         ("matrix", "    runs-on: ${{ matrix.r }}"),
                         ("group", "    runs-on: {group: big}"),
                         ("bracket-vars", "    runs-on: ${{ vars['LINUX_RUNNER'] || 'ubuntu-latest' }}"),
                         ("folded", "    runs-on: >-\n      self-hosted"),
                         ("quoted-hosted", "    runs-on: 'ubuntu-latest'"),
                         ("trailing-comment", "    runs-on: ubuntu-latest # hosted"),
                         ("empty", "    runs-on:"),
                         ("list-item-runs-on", "    - runs-on: [self-hosted]"),
                         ("variable-elsewhere", "    runs-on: ubuntu-latest\n    env:\n      R: ${{ vars.LINUX_RUNNER }}"),
                         ("label-in-a-matrix", "    strategy:\n      matrix:\n        r: [self-hosted]"),
                         ("label-in-a-string", "    with:\n      labels: '[\"self-hosted\"]'"),
                         ("single-quoted-matrix-value", "    strategy:\n      matrix:\n        r: 'self-hosted'"),
                         ("double-quoted-matrix-value", '    strategy:\n      matrix:\n        r: "self-hosted"'),
                         ("single-quoted-flow-item", "    strategy:\n      matrix:\n        r: ['self-hosted']"),
                         ("single-quoted-block-item", "    labels:\n      - 'self-hosted'"),
                         ("block-list-label-elsewhere", "    labels:\n      - self-hosted"),
                         ("lever-outside-ci", f"    runs-on: {LEVERS['macos'][0]}"),
                         ("exception-in-another-file", "    runs-on: [self-hosted, proxenos-ci, macos, arm64]")):
        lint_row(label, "other.yml", job + lines + "\n", False)
    lint_row("yaml-extension", "other.yaml", job + "    runs-on: [self-hosted]\n", False)
    lint_row("lever-in-ci", WORKFLOW.name, job + f"    runs-on: {LEVERS['macos'][0]}\n", True)
    lint_row("exception-in-its-file", "runner-selftest.yml",
             job + "    runs-on: [self-hosted, proxenos-ci, macos, arm64]\n", True)
    for label, value in (("unlisted-hosted-name", "ubuntu-24.04"), ("hosted-shaped-label", "macos-15-arm64"),
                         ("hosted-prefix-label", "ubuntu-proxenos")):
        lint_row(label, "other.yml", job + f"    runs-on: {value}\n", False)
    selftest = ("name: s\non:\n  # a comment line is dropped\n  workflow_dispatch:\n\njobs:\n  x:\n"
                "    runs-on: [self-hosted, proxenos-ci, windows, x64]\n")

    def excepted_row(label, body, want):
        problems = excepted_file_problems("runner-selftest-windows.yml", body)
        check(f"runner-exceptions-{label}-{'passes' if want else 'fails'}", (not problems) == want,
              "\n".join(problems) or "no problem found, want one")

    excepted_row("dispatch-only", selftest + "    steps:\n      - run: git push --dry-run  # a word, not an event\n"
                 "        with:\n          status: \"success\",\n", True)
    excepted_row("stale-line", selftest.replace("x64]", "x64, x]"), False)
    for label, on in (("pull-request-key", "on:\n  workflow_dispatch:\n  pull_request:\n"),
                      ("unlisted-event-key", "on:\n  workflow_dispatch:\n  project_card:\n"),
                      ("quoted-key", "on:\n  workflow_dispatch:\n  'pull_request_target':\n"),
                      ("inline-list", "on: [workflow_dispatch, push]\n"),
                      ("inline-one", "on: merge_group\n"),
                      ("inline-dispatch", "on: workflow_dispatch\n"),
                      ("flow-mapping-key", "on:\n  workflow_dispatch:\n  push: {branches: [main]}\n"),
                      ("block-list", "on:\n  - workflow_dispatch\n  - issue_comment\n"),
                      ("dispatch-with-inputs", "on:\n  workflow_dispatch:\n    inputs: {}\n"),
                      ("second-on-key", "on:\n  workflow_dispatch:\n'on':\n  push:\n"),
                      ("no-on-key", "")):
        excepted_row(label, selftest.replace("on:\n  # a comment line is dropped\n  workflow_dispatch:\n", on), False)
    lint_row("hosted-and-prose", "other.yml", job + "    runs-on: macos-15\n    steps:\n"
             "      - name: Reset (self-hosted only)\n        if: runner.environment == 'self-hosted'\n"
             "      # runs-on: [self-hosted]\n"
             "        if: 'self-hosted' != runner.environment && runner.environment == \"self-hosted\"\n", True)


def route_rows(all_jobs, root):
    """preflight's `route` step: a fork's pull request routes hosted; a queue run whose newest entry is a fork's fails."""
    script = run_script(step(all_jobs["preflight"], "- id: route"))
    root = root / "route"
    bin_dir = root / "bin"
    bin_dir.mkdir(parents=True)
    calls, output, body = root / "gh-calls", root / "output", root / "gh-body"
    gh = bin_dir / "gh"
    gh.write_text(f'#!/bin/sh\necho "$*" >>{calls}\n[ -z "$GH_FAIL" ] || {{ echo "gh: HTTP 502" >&2; exit 1; }}\n'
                  f'cat {body}\n')
    gh.chmod(0o755)
    sha = "0123456789abcdef0123456789abcdef01234567"
    queue = f"refs/heads/gh-readonly-queue/main/pr-42-{sha}"
    lookup = [f"api repos/{REPO}/pulls/42"]

    def pull(repo):
        return {"number": 42, "head": {"sha": sha, "repo": None if repo is None else {"full_name": repo}}}

    # want: True or False (the output), or "fail" (a nonzero exit, nothing written).
    def row(name, want, event, head_repo="", head_ref="", base_ref="refs/heads/main", answer=None, gh_fail=False,
            says=(), warns=False, gh_calls=(), output_path=None):
        calls.write_text("")
        output.write_text("")
        body.write_text(answer if isinstance(answer, str) else json.dumps(answer))
        env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"],
                   GITHUB_OUTPUT=str(output_path or output), EVENT=event, REPO=REPO, HEAD_REPO=head_repo,
                   HEAD_REF=head_ref, BASE_REF=base_ref, GH_FAIL="1" if gh_fail else "")
        result = subprocess.run(["bash", "-c", script], cwd=root, env=env, capture_output=True, text=True)
        log = result.stdout + result.stderr
        problems = []
        if want == "fail":
            if result.returncode == 0 or output.read_text():
                problems.append(f"exit {result.returncode}, output {output.read_text()!r}, want a failure and no output")
            if "::error::" not in log:
                problems.append("no ::error:: line")
        elif result.returncode != 0 or output.read_text() != f"self_hosted_ok={str(want).lower()}\n":
            problems.append(f"exit {result.returncode}, output {output.read_text()!r}, want self_hosted_ok={want}")
        problems += [f"log lacks {text!r}" for text in says if text not in log]
        if ("::warning::" in log) != warns:
            problems.append("a ::warning:: was " + ("expected" if warns else "not expected"))
        if calls.read_text().splitlines() != list(gh_calls):
            problems.append(f"gh calls {calls.read_text().splitlines()} != {list(gh_calls)}")
        check(f"route-{name}", not problems, "\n".join(problems) + "\n" + log)

    row("pull-request-same-repo-self-hosted", True, "pull_request", head_repo=REPO,
        says=("the head is a branch of",))
    row("pull-request-fork-hosted", False, "pull_request", head_repo="outsider/proxenos",
        says=("outsider/proxenos is not",))
    row("pull-request-same-name-other-owner-hosted", False, "pull_request", head_repo="outsider/" + REPO.split("/")[1])
    row("pull-request-deleted-fork-hosted", False, "pull_request", says=("a deleted fork",))
    for event in ("push", "workflow_dispatch"):
        row(f"{event.replace('_', '-')}-keeps-the-levers", True, event, says=(f"{event}; the routing levers",))
    row("unknown-event-hosted", False, "schedule", says=("no routing rule for schedule",), warns=True)

    # The queue: its newest entry, from the queue branch's name, must be a
    # branch here; anything else fails the run, never a hosted downgrade.
    row("queue-same-repo-entry-self-hosted", True, "merge_group", head_ref=queue, answer=pull(REPO),
        says=("newest entry #42",), gh_calls=lookup)
    row("queue-fork-entry-fails", "fail", "merge_group", head_ref=queue, answer=pull("outsider/proxenos"),
        says=("outsider/proxenos is not",), gh_calls=lookup)
    row("queue-same-name-other-owner-entry-fails", "fail", "merge_group", head_ref=queue,
        answer=pull("outsider/" + REPO.split("/")[1]), gh_calls=lookup)
    row("queue-deleted-fork-entry-fails", "fail", "merge_group", head_ref=queue, answer=pull(None),
        says=("a deleted fork",), gh_calls=lookup)
    row("queue-lookup-error-fails", "fail", "merge_group", head_ref=queue, gh_fail=True,
        says=("cannot look up pull request #42",), gh_calls=lookup)
    for label, answer in (("not-json", "<html>"), ("not-an-object", [pull(REPO)]), ("no-head", {"number": 42}),
                          ("head-not-an-object", {"number": 42, "head": "x"}), ("empty", "")):
        row(f"queue-lookup-{label}-fails", "fail", "merge_group", head_ref=queue, answer=answer,
            says=("cannot read pull request #42",), gh_calls=lookup)
    for label, head_ref, base_ref in (
            ("no-head-ref", "", "refs/heads/main"),
            ("no-base-ref", queue, ""),
            ("other-base", queue, "refs/heads/release"),
            ("not-a-queue-branch", "refs/heads/feature/pr-42-" + sha, "refs/heads/main"),
            ("short-sha", queue[:-1], "refs/heads/main"),
            ("upper-hex", queue[:-1] + "A", "refs/heads/main"),
            ("suffix", queue + "-x", "refs/heads/main"),
            ("no-number", f"refs/heads/gh-readonly-queue/main/pr--{sha}", "refs/heads/main"),
            ("zero-led-number", f"refs/heads/gh-readonly-queue/main/pr-042-{sha}", "refs/heads/main"),
            ("nested-base", f"refs/heads/gh-readonly-queue/main/x/pr-42-{sha}", "refs/heads/main")):
        row(f"queue-branch-{label}-fails", "fail", "merge_group", head_ref=head_ref, base_ref=base_ref,
            answer=pull(REPO))
    # A failed write of the answer fails the step: no silent hosted downgrade.
    row("output-unwritable-fails", "fail", "push", output_path=root)


def main():
    text = WORKFLOW.read_text()
    all_jobs = jobs(text)
    structure(text, all_jobs)
    lever_rows(text)
    verdict_rows(all_jobs["ci-gate"])
    sbom_rows()
    release_rows()
    local_build_rows()
    with tempfile.TemporaryDirectory() as temp:
        preflight_rows(all_jobs, Path(temp))
        route_rows(all_jobs, Path(temp))
        directive_rows(all_jobs, Path(temp))
        firecracker_embed_rows(text, all_jobs, Path(temp))
        tag_policy_rows(Path(temp))
        windows_rows(Path(temp))
    print(f"{'FAILED' if failures else 'ok'}: {failures} failing row(s)")
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
