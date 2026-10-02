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
list is every job except the main-only producers, those producers stay
main-gated and independent of preflight, and the job guards, permissions and
cache settings the verdict relies on.
"""
import itertools
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import textwrap

WORKFLOW = Path(".github/workflows/ci.yml")
# Main-only and slow (60-90 min); verify-close.sh judges them on the push run.
PRODUCERS = {"proxd-artifact-linux", "proxd-artifact-macos", "proxd-artifact-windows",
             "guest-image-macos", "guest-image-windows"}
# Run on every push to main (Q8: they refresh main's caches), so they must
# succeed even when preflight skips a post-merge push.
PUSH_LANES = ("app", "license", "ee")
MANDATORY_ON_PUSH = ("preflight", "guest-image-firecracker") + PUSH_LANES
# May be skipped on that push, never failed or cancelled.
MAY_SKIP_ON_PUSH = ("linux", "macos", "windows", "linux-app-build", "docs-tracker", "agent-hooks",
                    "fuzz")
PREFLIGHT_RUN = "needs.preflight.outputs.run == 'true'"
SAVE_IF = "save-if: ${{ github.event_name != 'merge_group' }}"
REPO = "proxenos-systems/proxenos"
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


def structure(text, all_jobs):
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
        check(f"producer-{producer}-main-only", job_key(block, "if") == "github.ref == 'refs/heads/main'",
              f"if: {job_key(block, 'if')}")
        chain, todo = set(), [producer]
        while todo:
            for dep in needs_of(all_jobs[todo.pop()]):
                if dep not in chain:
                    chain.add(dep)
                    todo.append(dep)
        check(f"producer-{producer}-no-preflight", "preflight" not in chain, f"needs chain {sorted(chain)}")
        check(f"producer-{producer}-cache-untouched", "save-if" not in block)
    check("gate-always", job_key(gate, "if") == "always()", f"if: {job_key(gate, 'if')}")
    check("gate-hosted", job_key(gate, "runs-on") == "ubuntu-latest", f"runs-on: {job_key(gate, 'runs-on')}")
    check("gate-no-display-name", job_key(gate, "name") is None,
          "a `name:` would rename the check the ruleset and preflight look up")
    others = [p.name for p in WORKFLOW.parent.glob("*.y*ml")
              if p != WORKFLOW and re.search(r"^  ci-gate:$|^    name: ci-gate$", p.read_text(), re.M)]
    check("gate-name-unique", not others, f"also in {others}")

    # The triggers: the queue's run, beside the PR and main-push runs.
    triggers = text.split("\non:\n", 1)[1].split("\n\n", 1)[0]
    for trigger in ("  push:\n    branches: [main]\n", "  pull_request:\n",
                    "  merge_group:\n    types: [checks_requested]\n"):
        check(f"trigger-{trigger.split(':')[0].strip()}", trigger in triggers + "\n", triggers)

    # Every lane behind preflight keeps `needs: preflight`, so a failed
    # preflight skips it (red at ci-gate). Only Q8's three admit a push.
    for name in NEEDS:
        if name in ("preflight", "guest-image-firecracker"):
            continue
        block = all_jobs[name]
        guard = job_key(block, "if") or ""
        check(f"guard-{name}-needs-preflight", "preflight" in needs_of(block), f"needs {needs_of(block)}")
        if name in PUSH_LANES:
            check(f"guard-{name}-admits-push", guard == f"{PREFLIGHT_RUN} || github.event_name == 'push'", guard)
        else:
            check(f"guard-{name}-preflight-only", PREFLIGHT_RUN in guard and "event_name" not in guard
                  and "always()" not in guard, guard)
    check("guard-guest-image-unconditional", job_key(all_jobs["guest-image-firecracker"], "if") is None)

    # Queue runs restore main's caches and write none; producers are untouched.
    for name in NEEDS:
        block = all_jobs[name]
        for match in re.finditer(r"^      - uses: Swatinem/rust-cache@", block, re.M):
            cache = step(block, block[match.start() + 6:block.index("\n", match.start())])
            check(f"cache-{name}-no-queue-save", SAVE_IF in cache, cache)

    # Preflight's lookup needs actions: read, and job-level permissions
    # replace the workflow's, so contents must be restated.
    pre = all_jobs["preflight"]
    check("preflight-permissions", "    permissions:\n      contents: read\n      actions: read" in pre, pre[:400])
    check("preflight-token", "    env:\n      GH_TOKEN: ${{ github.token }}\n" in pre)
    decide = step(pre, "- id: decide")
    check("preflight-decide-env", env_of(decide) == {"EVENT": "${{ github.event_name }}",
                                                     "SHA": "${{ github.sha }}",
                                                     "REPO": "${{ github.repository }}"}, repr(env_of(decide)))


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
    verdict_row("push-skip-seven-skipped-five-mandatory-green", True, needs_json(run="false", **every_skipped), "push")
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
        picked = body[-1:] if "filter=latest" in jobs.group(2).split("&") else body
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

    def row(name, want, sha, event="push", says=(), gh=None, warns=False, gh_calls=None):
        fixture.write_text(json.dumps(gh or {}))
        calls.write_text("")
        output.write_text("")
        run_env = dict(env, PATH=str(bin_dir) + os.pathsep + env["PATH"], GH_CASE=str(fixture),
                       GH_LOG=str(calls), GITHUB_OUTPUT=str(output), GH_TOKEN="fake",
                       EVENT=event, SHA=sha, REPO=REPO)
        result = subprocess.run(["bash", "-c", script], cwd=repo, env=run_env, capture_output=True, text=True)
        log = result.stdout + result.stderr
        problems = []
        if result.returncode != 0 or output.read_text() != f"run={str(want).lower()}\n":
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

    row("pull-request-runs", True, differs, event="pull_request", gh_calls=[])
    row("merge-group-runs", True, differs, event="merge_group", gh_calls=[])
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


def main():
    text = WORKFLOW.read_text()
    all_jobs = jobs(text)
    structure(text, all_jobs)
    verdict_rows(all_jobs["ci-gate"])
    with tempfile.TemporaryDirectory() as temp:
        preflight_rows(all_jobs, Path(temp))
    print(f"{'FAILED' if failures else 'ok'}: {failures} failing row(s)")
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
