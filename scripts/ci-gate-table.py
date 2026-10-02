#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
"""Execute ci.yml's actual ci-gate verdict step against fixtures.

The verdict runs under bash with the real jq, fed the `toJSON(needs)` shape
GitHub supplies. The expectations below are this file's own statement of the
rule, never read back from the workflow, so an edit to either side shows up as
a failed row. Structural assertions pin what the rows cannot reach: the needs
list is every job except the main-only producers, and those producers stay
main-gated and independent of preflight.
"""
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import textwrap

WORKFLOW = Path(".github/workflows/ci.yml")
# Main-only and slow (60-90 min); verify-close.sh judges them on the push run.
PRODUCERS = {"proxd-artifact-linux", "proxd-artifact-macos", "proxd-artifact-windows",
             "guest-image-macos", "guest-image-windows"}
# Must succeed even when preflight skips a post-merge push to main.
MANDATORY_ON_PUSH = ("preflight", "guest-image-firecracker")
# May be skipped on that push, never failed or cancelled.
MAY_SKIP_ON_PUSH = ("linux", "macos", "windows", "app", "linux-app-build", "license", "ee",
                    "docs-tracker", "agent-hooks", "fuzz")
NEEDS = MANDATORY_ON_PUSH + MAY_SKIP_ON_PUSH
CONTEXTS = {"pull_request": "refs/pull/1/merge",
            "merge_group": "refs/heads/gh-readonly-queue/main/pr-1-0123456789abcdef",
            "push": "refs/heads/main"}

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
    parts = re.split(r"^  ([a-z0-9_-]+):\n", body, flags=re.M)
    return dict(zip(parts[1::2], parts[2::2]))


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


def main():
    text = WORKFLOW.read_text()
    all_jobs = jobs(text)
    gate = all_jobs["ci-gate"]

    # Structure: completeness, producer gating, the exact name.
    expected = set(all_jobs) - {"ci-gate"} - PRODUCERS
    declared = needs_of(gate)
    check("needs-complete", set(declared) == expected and len(declared) == len(set(declared)),
          f"missing {sorted(expected - set(declared))}, extra {sorted(set(declared) - expected)}")
    check("needs-match-table", set(declared) == set(NEEDS),
          f"workflow {sorted(declared)} vs table {sorted(NEEDS)}")
    check("producers-exist", PRODUCERS <= set(all_jobs), f"{sorted(PRODUCERS - set(all_jobs))}")
    for producer in sorted(PRODUCERS & set(all_jobs)):
        block = all_jobs[producer]
        check(f"producer-{producer}-main-only", job_key(block, "if") == "github.ref == 'refs/heads/main'",
              f"if: {job_key(block, 'if')}")
        chain, todo = set(), [producer]
        while todo:
            for dep in needs_of(all_jobs[todo.pop()]):
                if dep not in chain:
                    chain.add(dep)
                    todo.append(dep)
        check(f"producer-{producer}-no-preflight", "preflight" not in chain, f"needs chain {sorted(chain)}")
    check("gate-always", job_key(gate, "if") == "always()", f"if: {job_key(gate, 'if')}")
    check("gate-hosted", job_key(gate, "runs-on") == "ubuntu-latest", f"runs-on: {job_key(gate, 'runs-on')}")
    check("gate-no-display-name", job_key(gate, "name") is None,
          "a `name:` would rename the check the ruleset and preflight look up")
    others = [p.name for p in WORKFLOW.parent.glob("*.y*ml")
              if p != WORKFLOW and re.search(r"^  ci-gate:$|^    name: ci-gate$", p.read_text(), re.M)]
    check("gate-name-unique", not others, f"also in {others}")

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
                verdict_row(f"{event}-{need}-{bad}", False, needs_json(**{need: bad}), event)
        for label, run in (("absent", None), ("empty", ""), ("upper", "TRUE"), ("garbage", "yes"),
                           ("bool", True), ("null", "null")):
            verdict_row(f"{event}-run-{label}", False, needs_json(run=run), event)
        if event != "push":
            verdict_row(f"{event}-run-false", False, needs_json(run="false"), event)
            verdict_row(f"{event}-run-false-on-main-ref", False,
                        needs_json(run="false", **{n: "skipped" for n in MAY_SKIP_ON_PUSH}),
                        event, "refs/heads/main")
    verdict_row("malformed-needs", False, "not json{", "pull_request")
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
    for need in NEEDS:
        for bad in ("failure", "cancelled", "neutral"):
            verdict_row(f"push-skip-{need}-{bad}", False, needs_json(run="false", **{**every_skipped, need: bad}), "push")
    for need in MANDATORY_ON_PUSH:
        verdict_row(f"push-skip-mandatory-{need}-skipped", False,
                    needs_json(run="false", **{**every_skipped, need: "skipped"}), "push")

    print(f"{'FAILED' if failures else 'ok'}: {failures} failing row(s)")
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
