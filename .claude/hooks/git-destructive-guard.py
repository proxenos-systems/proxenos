#!/usr/bin/env python3
# Deny -- at the point of action -- a git command that would discard work that
# is not committed anywhere.  PreToolUse hook on Bash, wired in
# .claude/settings.json (repo scope) and, with --global, in a seat's
# ~/.claude/settings.json (user scope) so non-proxenos repos get it too.
#
# WHY THIS EXISTS.  2026-08-15: `git reset --hard HEAD~1` in a dirty tree
# destroyed four files of uncommitted work; nothing recovered them.  The rule
# that followed ("run `git status --short` first; if it prints anything, stop")
# lived as a memory the model had to recall and then choose to obey, and the
# recall check found a session that performed every check and then offered to
# skip the backup.  This hook makes the rule structural: the destructive shape
# is refused BEFORE it runs, the refusal shows exactly what would be lost, and
# the human -- not the model -- decides by typing `! git ...` in the prompt
# (the `!` prefix runs the line in the session without going through the tool
# call, so no hook sees it).  That is the ONE sanctioned escape.
#
# WHAT IT CATCHES (per segment, after a quote-aware split and heredoc/comment
# stripping; cwd tracked across `cd` segments, `git -C`, `env -C` and `sudo -D`):
#   whole-tree  reset --hard|--merge · checkout -f · stash drop|clear
#               -> deny when tracked changes exist in the resolved cwd
#                  (stash: when the stash has entries -- those are the loss)
#   clean       clean with -f/--force and no -n/--dry-run/-i, optionally scoped
#               `-- <paths>`  -> deny when untracked (with -x: ignored) files
#               exist under the paths; the reason lists only those files
#   path-scoped checkout [<tree-ish>] -- <paths> · checkout <path> (a path that
#               is not a ref) · restore <paths> (not --staged-only)
#               -> deny when tracked changes exist UNDER THOSE PATHS (kickoff
#               D3): this is the splice-restore habit the recall memory forbids
#               (55 of 84 historical path-scoped calls); the reason names the
#               post-hoc recovery and the pre-emptive pattern
#   branch -D   branch -D|--delete --force <b>  -> deny when <b> is an ancestor
#               of neither HEAD nor main/origin/main (the exact case `-d`
#               refuses); tree state irrelevant.  A SQUASH-merged branch is
#               never an ancestor, so this false-denies after every squash
#               merge: that is why `allow_squash_merge=false` is set on every
#               repo this hook guards (kickoff D5), and the reason says
#               "`git fetch` first" for the merged-but-not-yet-pulled case.
#
# WHAT IT DOES NOT CATCH (documented, not fixtures).  This is a tripwire
# against a habit, not a control against an adversarial composer: `sh -c
# "git reset --hard"`, `rm -rf .git`, a splice loop written as a heredoc
# script and then executed (`bash /tmp/splice.sh` -- the hook sees `bash`,
# not the `git checkout -q -- "$F"` inside; 2 of 4 historical `-q` hits),
# `git -c` tricks, `--work-tree=` (skipped, fail-open).  `! git ...`, `if git
# ...`, `exec git ...` ARE caught (wrapper tokens) -- see WRAPPERS in shellsplit.py.  A path argument that
# is an unexpanded variable (`"$F"`) falls back to the whole-tree check, so
# the in-line `for F in ...; do git checkout -- "$F"; done` loop IS caught.
#
# RELEASE PATH (operator rulings rr-w1-3, rr-w1-4, rr-w1-8, 2026-11-05/06).  A
# `v*` tag starts release.yml, whose signing jobs run in the `desktop-release`
# environment and end in a DRAFT Release that the operator alone approves and
# publishes (docs/build/release.md).  Agent sessions push as the operator's
# GitHub login, so GitHub cannot tell an agent's tag, approval or publish from
# the operator's: until agents get their own identity (the real fix,
# docs/release-engineering-followups.md), this hook is the only thing between
# an agent and those steps.  Refused regardless of tree state or cwd:
#   git tag     creating, forcing or deleting any `v*` tag (list/verify modes
#               pass: -l/--list, -v/--verify, -n, --contains, --points-at,
#               --merged, --no-merged, and bare `git tag`)
#   git push    --tags, --follow-tags, --mirror, or a refspec with a
#               `v<digit>…`, `refs/tags/v*` or `tags/v*` side, `tag v*` or
#               `tag "$T"`, or a glob covering refs/tags/ (`:v1` and
#               `--delete v1` included).  A bare `vllm-tool` is a branch.
#   gh release  every subcommand but the reads `view`, `list`/`ls`,
#               `download`, `verify`, `verify-asset`: an allow-list, so a new write subcommand is
#               refused without an edit here
#   gh api      a non-GET call on `repos/<o>/<r>/releases` or below, or on
#               `repos/<o>/<r>/actions/runs/<id>/pending_deployments` (the
#               approval of a waiting deployment).  The method is -X/--method
#               if given, else POST when any of -f/-F/--field/--raw-field/
#               --input is given (gh's own rule), else GET.  Any host, so
#               the uploads.github.com asset endpoint counts.  `gh api
#               graphql` (or `/graphql`, or a full URL) naming
#               `approveDeployments`, a createRef naming `refs/tags/v`, any
#               updateRef/updateRefs/deleteRef (they take a node id, so the
#               target can't be read), or a create/update/delete
#               RepositoryRuleset or Environment mutation; and a non-GET call on
#               `repos/<o>/<r>/git/refs/tags/v*` or `…/tags/$T`, or on
#               `git/refs` naming `refs/tags/v` or `refs/tags/$` (a tag made
#               through the API starts release.yml).  Every `repos/<o>/<r>/`
#               path above also counts as `repositories/<id>/`, the numeric-id
#               form GitHub's pagination links use.
#   settings    the release's own settings (rr-release-env-10): a non-GET
#               `gh api` on repos/<o>/<r>/rulesets…, …/environments… (its
#               secrets, variables and deployment-branch policies included),
#               …/actions/secrets…, …/actions/variables…, or
#               orgs/<org>/rulesets…|actions/secrets…|actions/variables…; and
#               every `gh secret` and `gh variable` subcommand but `list` and
#               `gh variable get`.  `gh ruleset` has only view/list/check and
#               passes.
#   curl, wget, http, xh   any call naming `pending_deployments` or
#               `approveDeployments`, and any call naming a GitHub API host
#               (api.github.com, uploads.github.com, or an /api/v3/ path)
#               with a releases, git/refs, rulesets, environments or Actions
#               secrets/variables path, or a GraphQL ref/ruleset/environment
#               mutation; whatever the method (reads use `gh api`)
#               GHES: REST `/api/v3/` only.  GHES `/api/graphql` and
#               `/api/uploads/` are a known miss (no GHES is in use).
#   shell variables   a push side or ref value whose fixed part names a tag
#               (`v$V`, `tags/$T`, `refs/tags/$T`, and any side after `tag`)
#               counts; a bare `"$X"` push side does NOT (a known miss:
#               branch pushes use it)
# This STOPS MISTAKES, NOT ATTACKS: `sh -c`, a script file, `git update-ref
# refs/tags/v*`, another API client or language, and the web UI all get past
# it.  The escape is the same as above: the operator runs the line with `!`.
# They fire in the repo hook AND the user-scope --global copy (operator
# ruling, rr-release-env-1 Q2): a session in another repo can `cd` here or
# name this repo with -R.
#
# FAIL OPEN.  Anything unparseable, any git subprocess failure, a cwd that is
# not a repo -> exit 0, no output.  A wrong deny is worse than today (today is
# no guard at all); a missed deny is today's baseline.  The porcelain check is
# the ground truth, so the parser only has to be right about WHICH check to
# run, not about whether the tree is dirty.
#
# --global: user-scope invocation.  Exit 0 without looking when the project
# ships its own copy of this file (`$CLAUDE_PROJECT_DIR/.claude/hooks/
# git-destructive-guard.py` exists), so a repo that carries the hook fires it
# exactly once even when both scopes match.  The user-scope settings line is
# the same shell probe as the repo one with an absolute path into a checkout
# of this repo plus `--global`.
#
# Self-test (builds throwaway repos under a tempdir; needs `git`):
#   python3 .claude/hooks/git-destructive-guard.py --test
# Siblings: shellsplit.py (shared segment split) · prose-grep-warn.py (warn) ·
# running-script-guard.py (deny on Edit|Write of a running shell script).

import json
import os
import re
import shlex
import subprocess
import sys

from shellsplit import WRAPPER_VALUE_OPTS, command_head, split_segments, strip_heredocs

HOOK_BASENAME = "git-destructive-guard.py"
# A project copy silences the --global copy only when it carries the release
# rules too: an older project copy (another repo that vendored it, or a
# proxenos worktree behind the release-env merge) would otherwise leave the
# session with none.  Bump on a change to the release rules' scope.
RELEASE_RULES_VERSION = 2
RELEASE_RULES_MARKER = "RELEASE_RULES_VERSION = "
# git global options that take a value as the NEXT token.
GIT_VALUE_OPTS = {"-C", "-c", "--exec-path", "--git-dir", "--work-tree",
                  "--namespace", "--super-prefix", "--config-env"}
# Presence of any of these means the segment's tree is not the cwd's: skip it.
GIT_TREE_OVERRIDES = ("--git-dir", "--work-tree", "--bare")
PORCELAIN_CAP = 20
GIT_TIMEOUT = 5

ESCAPE = ("If the loss is intended, the HUMAN runs it: the operator types "
          "`! git ...` at the Claude Code prompt, which executes outside the "
          "tool call. A `!` inside a Bash tool command is NOT that -- it only "
          "negates the exit status and this guard treats it as the same "
          "command. Do not retry with a prefix; report the refusal.")
WHOLE_TREE_ALTERNATIVES = (
    "Sanctioned alternatives: `git stash push -u` (then confirm with "
    "`git stash list`), a commit on a branch, or a worktree for the "
    "experiment.")
PATH_ALTERNATIVES = (
    "This session made the changes under that path, so it can reverse them "
    "itself: `git diff -- <path>` shows what is there. Pre-emptive pattern for "
    "a splice: read the file into a variable BEFORE editing and restore it in "
    "`finally`, instead of a post-hoc `checkout --`.")
STASH_ALTERNATIVES = (
    "A stash is the only copy of what it holds. `git stash show -p <entry>` "
    "to inspect; `git stash pop`/`apply` to bring it back first; `git stash "
    "branch <name>` to keep it as a commit.")
BRANCH_ALTERNATIVES = (
    "`git branch -d` refuses exactly this case. If the branch WAS merged "
    "remotely, `git fetch` first so origin/main knows; otherwise `git tag "
    "keep/<branch> <branch>` or `git merge --no-ff` before deleting.")


# --------------------------------------------------------------------------
# Parsing


def split_git_globals(args, cwd):
    """Consume git's global options. Returns (cwd, subcommand, subargs) or
    None when the tree is overridden (fail open) or no subcommand follows."""
    i = 0
    while i < len(args):
        t = args[i]
        if not t.startswith("-"):
            return cwd, t, args[i + 1:]
        if t.startswith(GIT_TREE_OVERRIDES):
            return None
        if t.startswith("-C") and len(t) > 2:
            cwd = os.path.join(cwd, t[2:])
            i += 1
        elif t in GIT_VALUE_OPTS:
            if i + 1 >= len(args):
                return None
            if t == "-C":
                cwd = os.path.join(cwd, args[i + 1])
            i += 2
        else:
            i += 1  # --no-pager, -p, --literal-pathspecs, --foo=bar, ...
    return None


def short_flags(args):
    """Letters from every bundled short option (-fdx -> f d x)."""
    letters = set()
    for a in args:
        if re.fullmatch(r"-[A-Za-z]+", a):
            letters.update(a[1:])
    return letters


def positional(args, value_flags=()):
    """Positional args and whether a `--` separator was present."""
    pos, seen_ddash = [], False
    i = 0
    while i < len(args):
        a = args[i]
        if not seen_ddash and a == "--":
            seen_ddash = True
        elif seen_ddash or not a.startswith("-") or a == "-":
            pos.append(a)
        elif a in value_flags:
            i += 1
        i += 1
    return pos, seen_ddash


def classify(sub, args):
    """Map a git subcommand to a (kind, detail) check, or None."""
    flags = short_flags(args)
    longs = {a.split("=", 1)[0] for a in args if a.startswith("--")}
    if sub == "reset":
        if "--hard" in longs or "--merge" in longs:
            return ("tracked", [])
        return None
    if sub == "clean":
        if "n" in flags or "i" in flags or "--dry-run" in longs or "--interactive" in longs:
            return None
        if "f" not in flags and "--force" not in longs:
            return None  # git itself refuses without -f (clean.requireForce)
        paths, _ = positional(args, value_flags={"-e", "--exclude"})
        ignored = "x" in flags or "X" in flags
        return ("untracked", {"paths": paths, "ignored": ignored})
    if sub == "checkout":
        if "p" in flags or "--patch" in longs:
            return None
        if "f" in flags or "--force" in longs:
            return ("tracked", [])
        if flags & {"b", "B", "t"} or longs & {"--orphan", "--track", "--detach"}:
            return None
        pos, ddash = positional(args)
        if ddash:
            # `checkout [<tree-ish>] -- <paths>`: the tree-ish sits before `--`.
            before = []
            for a in args:
                if a == "--":
                    break
                if not a.startswith("-"):
                    before.append(a)
            paths = pos[len(before):]
            return ("tracked", paths) if paths else None
        if not pos:
            return None
        return ("checkout-ambiguous", pos)
    if sub == "restore":
        staged = "S" in flags or "--staged" in longs
        worktree = "W" in flags or "--worktree" in longs
        if staged and not worktree:
            return None  # index only; the worktree copy survives
        if "p" in flags or "--patch" in longs:
            return None
        paths, _ = positional(args, value_flags={"-s", "--source"})
        if not paths:
            return None  # git refuses: "you must specify path(s) to restore"
        return ("tracked", paths)
    if sub == "stash":
        pos, _ = positional(args)
        if pos and pos[0] in {"drop", "clear"}:
            return ("stash", pos[1:2])
        return None
    if sub == "branch":
        force = "D" in flags or ("d" in flags and "f" in flags) or (
            "--delete" in longs and ("--force" in longs or "f" in flags)) or (
            "D" in flags)
        if not force:
            return None
        names, _ = positional(args)
        # `branch -D` never takes a start-point; every positional is a name.
        return ("branch", names) if names else None
    return None


# --------------------------------------------------------------------------
# Release path (see RELEASE PATH above).  Pure token checks: no git, no cwd.

TAG_LIST_SHORTS = {"l", "v", "n"}
TAG_LIST_LONGS = {"--list", "--verify", "--contains", "--no-contains",
                  "--points-at", "--merged", "--no-merged"}
TAG_VALUE_FLAGS = {"-m", "-F", "-u", "--message", "--file", "--local-user",
                   "--cleanup", "--format", "--sort", "--trailer"}
PUSH_TAG_FLAGS = {"--tags", "--follow-tags", "--mirror"}
PUSH_VALUE_FLAGS = {"--repo", "-o", "--push-option", "--receive-pack", "--exec"}
GH_RELEASE_READS = {"view", "list", "ls", "download", "verify", "verify-asset"}
GH_API_VALUE_FLAGS = {"-X", "--method", "-H", "--header", "-f", "-F", "--field",
                      "--raw-field", "--input", "-q", "--jq", "-t", "--template",
                      "--hostname", "--cache", "-p", "--preview"}
GH_API_BODY_FLAGS = {"-f", "-F", "--field", "--raw-field", "--input"}
# A repository by name, or by numeric id: GitHub serves the same endpoints
# under /repositories/<id>/ and uses that form in its pagination Link headers.
REPO_PATH = r"(?:repos/[^/]+/[^/]+|repositories/\d+)"
GH_API_GUARDED = re.compile(
    r"^" + REPO_PATH + r"/(?:releases(?:/|$)|actions/runs/[^/]+/pending_deployments/?$)")
GH_API_TAG_REF = re.compile(r"^" + REPO_PATH + r"/git/refs/tags/(?:v|\$)")
GH_API_REFS = re.compile(r"^" + REPO_PATH + r"/git/refs/?$")
# The release's own settings: the tag ruleset, the desktop-release environment
# (its reviewer, its tag rule, its secrets), and repo/org Actions secrets and
# variables (operator ruling rr-release-env-10 (2)).
GH_API_SETTINGS = re.compile(
    r"^(?:" + REPO_PATH + r"/(?:rulesets|environments|actions/secrets|actions/variables)"
    r"|orgs/[^/]+/(?:rulesets|actions/secrets|actions/variables))(?:/|$)")
# `get` exists only on `gh variable`; it reads one variable.
GH_SETTINGS_READS = {"list", "ls", "get"}
HTTP_TOOLS = {"curl", "wget", "http", "https", "xh"}
APPROVAL_MARKERS = ("pending_deployments", "approveDeployments")
HTTP_API_HOST = re.compile(r"(?:^|//|@)(?:api|uploads)\.github\.com(?::\d+)?(?:/|$)|/api/v3/",
                           re.IGNORECASE)
# Anchored like the gh api rules, so a repo or owner NAMED `releases` is not
# a release path.
HTTP_GUARDED_PATH = re.compile(
    r"/(?:" + REPO_PATH + r"/(?:releases|git/refs|rulesets|environments|actions/secrets|actions/variables)"
    r"|orgs/[^/]+/(?:rulesets|actions/secrets|actions/variables))(?:/|$|\?)")
RELEASE_ESCAPE = (
    "Only the operator tags a release, approves a `desktop-release` "
    "deployment, or creates, edits or publishes a Release "
    "(docs/build/release.md). If the operator wants this line run, the "
    "operator types `! <the command>` at the Claude Code prompt. A `!` inside "
    "a Bash tool command is NOT that. Do not retry it another way; report the "
    "refusal.")


def is_v_tag(name):
    """A push refspec side that names a release tag.  A bare name counts only
    when version-shaped (`v<digit>`), so a branch such as `vllm-tool` pushes
    freely; `git tag` itself still refuses creating ANY `v*` name
    (git_tag_refusal), so a non-version `v*` tag can't be made here and then
    pushed.  `refs/tags/v*` and `tags/v*` (git expands it via `refs/%s`)
    always count, and so does a glob that covers refs/tags/ (`refs/tags/*`,
    `refs/*`, `+refs/*:refs/*`)."""
    name = name.lstrip("+")
    # A side whose fixed part already names a tag and whose rest is a shell
    # variable (`"v$V"`, `"refs/tags/$TAG"`) counts.  A bare `"$X"` does not:
    # `git push -u origin "$BRANCH"` is ordinary work (a stated known miss).
    return (name.startswith(("refs/tags/v", "tags/v", "v$", "tags/$", "refs/tags/$"))
            or ("*" in name and "refs/tags/".startswith(name.split("*", 1)[0]))
            or ("*" in name and name.split("*", 1)[0].startswith("refs/tags/"))
            or (re.match(r"v[0-9]", name) is not None and "/" not in name))


TAG_VALUE_SHORTS = {"m", "F", "u"}


def tag_args(args):
    """(short option letters, positionals) for `git tag`'s argv.  A bundle
    like `-am msg` or a glued `-mrelease` ends at its first value letter: the
    rest of the bundle, or else the next argument, is that option's value, so
    neither its letters nor the value count as flags or names."""
    letters, pos, i = set(), [], 0
    while i < len(args):
        a = args[i]
        if a == "--":
            pos += args[i + 1:]
            break
        if a in TAG_VALUE_FLAGS:
            i += 1
        elif re.fullmatch(r"-[A-Za-z][A-Za-z0-9]*", a):
            for j, letter in enumerate(a[1:], 1):
                if letter in TAG_VALUE_SHORTS:
                    if j == len(a) - 1:
                        i += 1  # the value is the next argument
                    break
                letters.add(letter)
        elif not a.startswith("-") or a == "-":
            pos.append(a)
        i += 1
    return letters, pos


def git_tag_refusal(args):
    flags, pos = tag_args(args)
    longs = {a.split("=", 1)[0] for a in args if a.startswith("--")}
    if (flags & TAG_LIST_SHORTS or longs & TAG_LIST_LONGS
            or any(re.fullmatch(r"-n\d+", a) for a in args)):
        return None
    deleting = "d" in flags or "--delete" in longs
    names = pos if deleting else pos[:1]
    # Any `v*` name, not only version-shaped ones: a tag made here can be
    # pushed to start release.yml at an older commit that has no tag-policy.
    hits = [n for n in names if n.startswith("v") or is_v_tag(n)]
    if hits:
        return "{} the release tag {}".format(
            "deletes" if deleting else "creates or moves", ", ".join(hits))
    return None


def git_push_refusal(args):
    longs = {a.split("=", 1)[0] for a in args if a.startswith("--")}
    if longs & PUSH_TAG_FLAGS:
        return "pushes tags in bulk ({})".format(
            ", ".join(sorted(longs & PUSH_TAG_FLAGS)))
    pos, _ = positional(args, value_flags=PUSH_VALUE_FLAGS)
    # pos[0] is the remote, unless --repo named it: then every positional is a
    # refspec.
    has_repo = "--repo" in longs
    hits = []
    refspecs = pos if has_repo else pos[1:]
    for k, refspec in enumerate(refspecs):
        # `tag <name>` means refs/tags/<name>: any `v*` name is a release tag.
        if k > 0 and refspecs[k - 1] == "tag" and refspec.startswith(("v", "$")):
            hits.append(refspec)
            continue
        hits += [side for side in refspec.split(":") if side and is_v_tag(side)]
    if hits:
        return "pushes the release tag {}".format(", ".join(hits))
    return None


def graphql_refusal(args):
    """The GraphQL release rules, for `gh api graphql` and the HTTP clients
    alike."""
    if any("approveDeployments" in a for a in args):
        return "approves a waiting deployment (GraphQL approveDeployments)"
    # createRef names its ref; updateRef/updateRefs/deleteRef take a node id,
    # so the target can't be read here: refuse them outright.
    if (any(re.search(r"\bcreateRef\b", a) for a in args)
            and any("refs/tags/v" in a or "refs/tags/$" in a for a in args)):
        return "writes the release tag ref (GraphQL createRef)"
    if any(re.search(r"\b(?:updateRefs?|deleteRef)\b", a) for a in args):
        return "moves or deletes a ref (GraphQL updateRef/updateRefs/deleteRef)"
    if any(re.search(r"\b(?:create|update|delete)(?:RepositoryRuleset|Environment)\b", a)
           for a in args):
        return "changes the release settings (GraphQL ruleset or environment mutation)"
    return None


def gh_api_refusal(args):
    method, body, endpoint = None, False, None
    i = 0
    while i < len(args):
        a = args[i]
        name, eq, value = a.partition("=")
        if a.startswith("--") and eq:  # --method=PATCH, --field=k=v
            if name == "--method":
                method = value
            body = body or name in GH_API_BODY_FLAGS
        elif a in GH_API_VALUE_FLAGS:
            if a in ("-X", "--method") and i + 1 < len(args):
                method = args[i + 1]
            body = body or a in GH_API_BODY_FLAGS
            i += 1
        elif re.match(r"-[XfF].", a):  # -XPATCH, -fkey=v, -Fkey=v
            if a[1] == "X":
                method = a[2:]
            else:
                body = True
        elif not a.startswith("-") and endpoint is None:
            endpoint = a
        i += 1
    if endpoint is None:
        return None
    # Any host: the asset-upload endpoint lives on uploads.github.com.
    path = re.sub(r"^https?://[^/]+/", "", endpoint).lstrip("/")
    path = path.split("?", 1)[0]
    path = re.sub(r"^api/v3/", "", path)  # a GHES REST URL
    if path in ("graphql", "api/graphql"):  # `/graphql` and the GHES spelling too
        return graphql_refusal(args)
    method = (method or ("POST" if body else "GET")).upper()
    if method != "GET" and GH_API_GUARDED.match(path):
        what = ("approves or rejects a waiting deployment"
                if "pending_deployments" in path else "writes a Release")
        return "{} ({} {})".format(what, method, path)
    if method != "GET" and GH_API_SETTINGS.match(path):
        return "changes the release settings ({} {})".format(method, path)
    # A `v*` tag made, moved or deleted through the refs API starts release.yml
    # exactly as `git push origin v1` does.
    if method != "GET" and (
            GH_API_TAG_REF.match(path)
            or (GH_API_REFS.match(path)
                and any("refs/tags/v" in a or "refs/tags/$" in a for a in args))):
        return "writes the release tag ref ({} {})".format(method, path)
    return None


def release_refusal(name, args):
    """A reason this segment is a release-path write, or None."""
    if name == "git":
        i = 0
        while i < len(args) and args[i].startswith("-"):
            i += 2 if args[i] in GIT_VALUE_OPTS else 1
        if i >= len(args):
            return None
        sub, rest = args[i], args[i + 1:]
        if sub == "tag":
            return git_tag_refusal(rest)
        if sub == "push":
            return git_push_refusal(rest)
        return None
    if name == "gh":
        pos, _ = positional(args, value_flags={"-R", "--repo"})
        if pos[:1] == ["release"]:
            if len(pos) > 1 and pos[1] not in GH_RELEASE_READS:
                return "runs `gh release {}`".format(pos[1])
            return None
        if pos[:1] in (["secret"], ["variable"]):
            if len(pos) > 1 and pos[1] not in GH_SETTINGS_READS:
                return "runs `gh {} {}` (only the operator changes the release's secrets and variables)".format(pos[0], pos[1])
            return None
        if pos[:1] == ["api"]:
            return gh_api_refusal(args[args.index("api") + 1:])
        return None
    if name in HTTP_TOOLS:
        if any(m in a for a in args for m in APPROVAL_MARKERS):
            return "calls the deployment-approval API directly"
        # Operator ruling rr-release-env-16, f3 (A): the same Release, tag-ref
        # and settings writes `gh api` is refused, sent over another client.
        # Any method: a read of these paths is refused too, and the reason
        # points at `gh api`, where reads pass.
        for a in args:
            if HTTP_API_HOST.search(a) and HTTP_GUARDED_PATH.search(a):
                return ("calls a Release, tag-ref or release-settings endpoint with `{}` "
                        "(use `gh api`: reads pass there)".format(name))
            if HTTP_API_HOST.search(a) and re.search(r"/graphql\b", a):
                what = graphql_refusal(args)
                if what:
                    return "{}, with `{}` (use `gh api graphql`: queries and branch refs pass there)".format(
                        what, name)
    return None


def release_deny_text(command, what):
    return "RELEASE-PATH COMMAND REFUSED: `{}` -- it {}.\n{}".format(
        command.strip(), what, RELEASE_ESCAPE)


# --------------------------------------------------------------------------
# Ground truth from git


def run_git(cwd, *argv):
    try:
        r = subprocess.run(["git", "-C", cwd] + list(argv), capture_output=True,
                           text=True, timeout=GIT_TIMEOUT)
    except (OSError, subprocess.SubprocessError):
        return None
    return r


def porcelain(cwd, paths, untracked=False, ignored=False):
    """Status lines that the destructive op would erase. None = fail open."""
    argv = ["status", "--porcelain", "--no-renames"]
    if untracked:
        argv.append("--untracked-files=all")
        if ignored:
            argv.append("--ignored")
    else:
        argv.append("--untracked-files=no")
    r = run_git(cwd, *(argv + ["--"] + list(paths)))
    if r is None or r.returncode != 0:
        return None
    lines = [ln for ln in r.stdout.splitlines() if ln.strip()]
    if untracked:
        keep = ("??",) + (("!!",) if ignored else ())
        lines = [ln for ln in lines if ln.startswith(keep)]
    return lines


def resolves(cwd, ref):
    r = run_git(cwd, "rev-parse", "--verify", "--quiet", ref + "^{commit}")
    return r is not None and r.returncode == 0


def is_ancestor(cwd, branch, of):
    r = run_git(cwd, "merge-base", "--is-ancestor", branch, of)
    return r is not None and r.returncode == 0


# --------------------------------------------------------------------------
# Decision


def fmt_lines(lines):
    shown = lines[:PORCELAIN_CAP]
    more = len(lines) - len(shown)
    body = "\n".join("  " + ln for ln in shown)
    if more > 0:
        body += "\n  ... +{} more".format(more)
    return body


def deny_text(command, cwd, headline, lines, alternatives):
    return ("DESTRUCTIVE GIT REFUSED: `{cmd}` in {cwd} -- {head}\n{lines}\n"
            "{alt} {esc}").format(cmd=command.strip(), cwd=cwd, head=headline,
                                  lines=fmt_lines(lines), alt=alternatives,
                                  esc=ESCAPE)


def decide_segment(seg_text, cwd, kind, detail):
    if kind == "checkout-ambiguous":
        # `checkout <x>` / `checkout <tree-ish> <paths>`: a ref is a switch
        # (git carries or refuses dirty changes itself); a non-ref that exists
        # under the cwd is a restore of that path.
        first = detail[0]
        if resolves(cwd, first):
            if len(detail) == 1:
                return None
            kind, detail = "tracked", detail[1:]
        elif os.path.lexists(os.path.join(cwd, first)):
            kind, detail = "tracked", detail
        else:
            return None
    if kind == "tracked":
        paths = list(detail)
        unresolved = [p for p in paths if "$" in p]
        scoped = bool(paths) and not unresolved
        lines = porcelain(cwd, paths if scoped else [])
        if not lines:
            return None
        if scoped:
            head = ("uncommitted changes under {} would be lost:"
                    .format(", ".join(paths)))
            alt = PATH_ALTERNATIVES
        elif unresolved:
            head = ("path {} is an unexpanded variable, so the whole tree was "
                    "checked; uncommitted changes would be lost:"
                    .format(", ".join(unresolved)))
            alt = PATH_ALTERNATIVES
        else:
            head = "uncommitted changes would be lost:"
            alt = WHOLE_TREE_ALTERNATIVES
        return deny_text(seg_text, cwd, head, lines, alt)
    if kind == "untracked":
        paths, ignored = detail["paths"], detail["ignored"]
        unresolved = [p for p in paths if "$" in p]
        lines = porcelain(cwd, [] if unresolved else paths, untracked=True,
                          ignored=ignored)
        if not lines:
            return None
        what = "untracked" + (" and ignored" if ignored else "")
        where = " under " + ", ".join(paths) if paths and not unresolved else ""
        head = "{} files{} would be deleted:".format(what, where)
        return deny_text(seg_text, cwd, head, lines, WHOLE_TREE_ALTERNATIVES)
    if kind == "stash":
        r = run_git(cwd, "stash", "list")
        if r is None or r.returncode != 0:
            return None
        entries = [ln for ln in r.stdout.splitlines() if ln.strip()]
        if not entries:
            return None
        if detail:
            entries = [e for e in entries if e.startswith(detail[0] + ":")] or entries
        head = "stash entries would be lost:"
        return deny_text(seg_text, cwd, head, entries, STASH_ALTERNATIVES)
    if kind == "branch":
        bases = [b for b in ("HEAD", "origin/main", "main") if resolves(cwd, b)]
        unmerged = []
        for name in detail:
            if not resolves(cwd, name):
                continue  # git reports the missing branch itself
            if not any(is_ancestor(cwd, name, b) for b in bases):
                r = run_git(cwd, "log", "--oneline", "-5", name)
                tip = (r.stdout.splitlines() if r and r.returncode == 0 else [])
                unmerged.append("{}: {}".format(name, tip[0] if tip else "?"))
        if not unmerged:
            return None
        head = ("branch not merged into {} -- its commits would become "
                "unreachable:".format("/".join(bases) or "HEAD"))
        return deny_text(seg_text, cwd, head, unmerged, BRANCH_ALTERNATIVES)
    return None


def check(hook_input):
    """Return a deny reason or None. Never raises (the caller fails open)."""
    if hook_input.get("tool_name") != "Bash":
        return None
    command = (hook_input.get("tool_input") or {}).get("command") or ""
    if not command or not re.search(
            r"\b(?:git|gh|curl|wget|https?|xh)\b|approveDeployments", command):
        return None
    cwd = hook_input.get("cwd") or os.getcwd()
    if not os.path.isdir(cwd):
        return None
    cwd_known = True
    for _piped, seg in split_segments(strip_heredocs(command)):
        if seg.lstrip().startswith("#"):
            continue
        try:
            tokens = shlex.split(seg, comments=True)
        except ValueError:
            continue
        if not tokens:
            continue
        head = tokens[0]
        if head in {"cd", "pushd"}:
            if len(tokens) == 1:
                cwd, cwd_known = os.path.expanduser("~"), True
            elif len(tokens) == 2 and "$" not in tokens[1] and tokens[1] != "-":
                cwd = os.path.join(cwd, os.path.expanduser(tokens[1]))
                cwd_known = os.path.isdir(cwd)
            else:
                cwd_known = False
            continue
        if head == "popd":
            cwd_known = False
            continue
        found = command_head(tokens)
        if found is None:
            continue
        name, args = found
        what = release_refusal(name, args)
        if what:
            return release_deny_text(seg, what)
        if name != "git" or not cwd_known:
            continue
        # env -C D, --chdir D, --chdir=D and sudo -D D, --chdir=D run git in D,
        # so D's tree is the one to check; a D that is not a directory here (a
        # variable included) is skipped like a failed `cd` (rr-hf-review1-triage-1).
        run_cwd, wrapper, k = cwd, None, 0
        while k < len(tokens) - len(args) - 1:
            t = tokens[k]
            if not t.startswith("-"):
                wrapper = t.rsplit("/", 1)[-1]
                k += 1
                continue
            value = tokens[k + 1] if t in WRAPPER_VALUE_OPTS.get(wrapper, ()) else None
            d = None
            if (wrapper, t) in (("env", "-C"), ("env", "--chdir"), ("sudo", "-D")):
                d = value
            elif wrapper in ("env", "sudo") and t.startswith("--chdir="):
                d = t[len("--chdir="):]
            if d is not None:
                run_cwd = os.path.join(run_cwd, os.path.expanduser(d))
            k += 1 if value is None else 2
        split = split_git_globals(args, run_cwd)
        if split is None:
            continue
        seg_cwd, sub, subargs = split
        if not os.path.isdir(seg_cwd):
            continue
        shape = classify(sub, subargs)
        if shape is None:
            continue
        reason = decide_segment(seg, os.path.normpath(seg_cwd), *shape)
        if reason:
            return reason
    return None


def project_ships_hook():
    """True when the project's own copy will fire with the release rules, so
    the --global copy can stay silent.  A copy without the marker (an older
    one) doesn't count."""
    root = os.environ.get("CLAUDE_PROJECT_DIR") or ""
    path = os.path.join(root, ".claude", "hooks", HOOK_BASENAME)
    if not root or not os.path.isfile(path):
        return False
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            head = f.read(16384)  # the constant sits near the top; no full read per call
    except OSError:
        return False
    found = re.search(r"^" + re.escape(RELEASE_RULES_MARKER) + r"(\d+)", head, re.M)
    return found is not None and int(found.group(1)) >= RELEASE_RULES_VERSION


def main(argv):
    if "--global" in argv and project_ships_hook():
        return 0  # the repo-scope entry fires; this scope stays silent
    try:
        data = json.load(sys.stdin)
        reason = check(data)
    except Exception:
        return 0  # fail OPEN
    if reason:
        print(json.dumps({"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "permissionDecision": "deny",
            "permissionDecisionReason": reason,
        }}))
    return 0


# --------------------------------------------------------------------------
# Self-test.  Two throwaway repos: DIRTY (tracked edit in a.txt, untracked
# scratch/tmp.log, a stash entry, a merged branch `merged` and an unmerged
# branch `wip`) and CLEAN (same history, nothing pending).  Every fixture is
# (name, command, repo, expect_deny, must_contain).


def _sh(cwd, *argv):
    subprocess.run(list(argv), cwd=cwd, check=True, capture_output=True)


def _git(cwd, *argv):
    _sh(cwd, "git", "-c", "user.name=fixture", "-c", "user.email=f@x",
        "-c", "commit.gpgsign=false", *argv)


def _make_repo(path, dirty):
    os.makedirs(path)
    _git(path, "init", "-q", "-b", "main")
    with open(os.path.join(path, "a.txt"), "w") as f:
        f.write("one\n")
    os.makedirs(os.path.join(path, "sub"))
    with open(os.path.join(path, "sub", "b.txt"), "w") as f:
        f.write("two\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "init")
    _git(path, "checkout", "-q", "-b", "merged")
    with open(os.path.join(path, "m.txt"), "w") as f:
        f.write("m\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "merged work")
    _git(path, "checkout", "-q", "main")
    _git(path, "merge", "-q", "--no-ff", "-m", "merge merged", "merged")
    _git(path, "checkout", "-q", "-b", "wip")
    with open(os.path.join(path, "w.txt"), "w") as f:
        f.write("w\n")
    _git(path, "add", ".")
    _git(path, "commit", "-q", "-m", "wip work")
    _git(path, "checkout", "-q", "main")
    if dirty:
        with open(os.path.join(path, "a.txt"), "a") as f:
            f.write("edited\n")
        _git(path, "stash", "push", "-q", "-m", "kept")
        with open(os.path.join(path, "a.txt"), "a") as f:
            f.write("edited again\n")
        os.makedirs(os.path.join(path, "scratch"))
        with open(os.path.join(path, "scratch", "tmp.log"), "w") as f:
            f.write("x\n")


def _fixtures(dirty, clean):
    d, c = "DIRTY", "CLEAN"
    heredoc = ("cat > /dev/null <<'EOF'\n# git reset --hard\ngit clean -ffdx\n"
               "git checkout -- a.txt\ngit branch -D wip\ngit stash drop\n"
               "`git restore a.txt`\nEOF\necho done")
    return [
        # whole-tree
        ("reset --hard, dirty (deny)", "git reset --hard", d, True, "a.txt"),
        ("reset --hard HEAD~1, dirty (deny)", "git reset --hard HEAD~1", d, True, None),
        ("reset --hard, clean (silent)", "git reset --hard", c, False, None),
        ("reset --soft, dirty (silent)", "git reset --soft HEAD~1", d, False, None),
        ("reset --merge, dirty (deny)", "git reset --merge", d, True, None),
        ("checkout -f, dirty (deny)", "git checkout -f main", d, True, None),
        ("checkout -f, clean (silent)", "git checkout -f main", c, False, None),
        ("checkout branch, dirty (silent: git decides)", "git checkout wip", d, False, None),
        ("checkout -b, dirty (silent)", "git checkout -b feature", d, False, None),
        # clean
        ("clean -ffdx, dirty (deny, lists scratch)", "git clean -ffdx", d, True, "scratch/tmp.log"),
        ("clean -fd, clean tree (silent)", "git clean -fd", c, False, None),
        ("clean -n, dirty (silent)", "git clean -n -d", d, False, None),
        ("clean -nfd bundled, dirty (silent)", "git clean -nfd", d, False, None),
        ("clean without -f, dirty (silent: git refuses)", "git clean -d", d, False, None),
        ("clean -f -- scratch, dirty (deny, scoped)", "git clean -f -- scratch", d, True, "under scratch"),
        ("clean -f -- sub, dirty (silent: nothing untracked there)", "git clean -f -- sub", d, False, None),
        # path-scoped (D3)
        ("checkout -- dirty path (deny)", "git checkout -- a.txt", d, True, "git diff -- <path>"),
        ("checkout -- clean path, dirty tree (silent)", "git checkout -- sub/b.txt", d, False, None),
        ("checkout -- dirty path, clean tree (silent)", "git checkout -- a.txt", c, False, None),
        ("checkout -- ., dirty (deny)", "git checkout -- .", d, True, None),
        ("checkout HEAD -- dirty path (deny)", "git checkout HEAD -- a.txt", d, True, None),
        ("checkout <path> without --, dirty (deny)", "git checkout a.txt", d, True, None),
        ("checkout HEAD <path> without --, dirty (deny)", "git checkout HEAD a.txt", d, True, None),
        ("checkout -q -- dirty path (deny)", "git checkout -q -- a.txt", d, True, None),
        ("restore dirty path (deny)", "git restore a.txt", d, True, None),
        ("restore clean path, dirty tree (silent)", "git restore sub/b.txt", d, False, None),
        ("restore --staged, dirty (silent: index only)", "git restore --staged a.txt", d, False, None),
        ("restore --staged --worktree, dirty (deny)", "git restore --staged --worktree a.txt", d, True, None),
        ("restore --source=HEAD~1 dirty path (deny)", "git restore --source=HEAD~1 a.txt", d, True, None),
        ("restore with no path, dirty (silent: git refuses)", "git restore", d, False, None),
        ("for-loop with \"$F\", dirty (deny via whole-tree fallback)",
         'for F in a.txt; do git checkout -- "$F"; done', d, True, "unexpanded"),
        ("for-loop with \"$F\", clean (silent)",
         'for F in a.txt; do git checkout -- "$F"; done', c, False, None),
        # stash
        ("stash drop with entries (deny)", "git stash drop", d, True, "kept"),
        ("stash clear with entries (deny)", "git stash clear", d, True, None),
        ("stash drop, empty stash (silent)", "git stash drop", c, False, None),
        ("stash push, dirty (silent)", "git stash push -u", d, False, None),
        # branch -D
        ("branch -D merged (silent)", "git branch -D merged", d, False, None),
        ("branch -D unmerged (deny)", "git branch -D wip", c, True, "wip"),
        ("branch --delete --force unmerged (deny)", "git branch --delete --force wip", c, True, None),
        ("branch -d unmerged (silent: git refuses)", "git branch -d wip", c, False, None),
        ("branch -D nonexistent (silent: git reports it)", "git branch -D nope", c, False, None),
        ("branch -D merged + unmerged (deny names only wip)", "git branch -D merged wip", c, True, "wip"),
        # cwd tracking
        ("cd sub && reset --hard, dirty (deny)", "cd sub && git reset --hard", d, True, None),
        ("cd sub && checkout -- b.txt, dirty (silent: b.txt clean)", "cd sub && git checkout -- b.txt", d, False, None),
        ("git -C sub reset --hard, dirty (deny)", "git -C sub reset --hard", d, True, None),
        ("cd elsewhere (nonexistent) then reset (silent: fail open)", "cd /nonexistent-dir-xyz && git reset --hard", d, False, None),
        ("cd \"$DIR\" then reset (silent: cwd unknown)", 'cd "$DIR" && git reset --hard', d, False, None),
        ("--work-tree override (silent: fail open)", "git --work-tree=/tmp reset --hard", d, False, None),
        # prose and non-commands
        ("heredoc body with every shape, dirty (silent)", heredoc, d, False, None),
        ("comment line, dirty (silent)", "# git reset --hard\nls", d, False, None),
        ("trailing comment, dirty (deny: the command is live)", "git reset --hard  # discard", d, True, None),
        ("echo mention, dirty (silent)", 'echo "run git reset --hard later"', d, False, None),
        ("single-quoted backtick mention, dirty (silent)", "echo 'see `git clean -ffdx`'", d, False, None),
        ("backtick substitution, dirty (deny: it executes)", "echo `git reset --hard`", d, True, None),
        ("chained after &&, dirty (deny)", "cargo test && git reset --hard", d, True, None),
        ("chained after ||, dirty (deny)", "cargo test || git checkout -- a.txt", d, True, None),
        ("not git at all (silent)", "cargo build --release", d, False, None),
        ("git status (silent)", "git status --short", d, False, None),
        ("git log mentioning reset (silent)", "git log --oneline --grep='reset --hard'", d, False, None),
        ("garbage: unbalanced quote (silent)", "git reset --hard 'oops", d, False, None),
        # The measured bypass (first user-scope probe, 2026-09-17): a Bash-tool
        # `! git ...` is bash's exit-status negation, not the operator escape.
        ("bang-prefixed in the tool call, dirty (deny)", "! git reset --hard", d, True, "HUMAN"),
        ("bang-prefixed clean -f -- path, dirty (deny)", "! git clean -f -- scratch/tmp.log", d, True, None),
        ("if git reset --hard; then (deny)", "if git reset --hard; then echo ok; fi", d, True, None),
        ("exec git reset --hard (deny)", "exec git reset --hard", d, True, None),
        ("env -u X git reset --hard (deny)", "env -u X git reset --hard", d, True, None),
        ("sudo -u u git clean -f (deny)", "sudo -u u git clean -f", d, True, None),
        ("nice -n 5 git checkout -f (deny)", "nice -n 5 git checkout -f main", d, True, None),
        ("/usr/bin/env git reset --hard (deny)", "/usr/bin/env git reset --hard", d, True, None),
        ("/usr/bin/sudo git reset --hard (deny)", "/usr/bin/sudo git reset --hard", d, True, None),
        ("/usr/bin/timeout 5 git reset --hard (deny)", "/usr/bin/timeout 5 git reset --hard", d, True, None),
        ("/usr/bin/env git status (silent)", "/usr/bin/env git status --short", d, False, None),
        ("bang-prefixed, clean tree (silent)", "! git reset --hard", c, False, None),
        # release path (rr-w1-3/-4/-8): refused on any tree, near-misses pass
        ("git tag v1 (deny)", "git tag v0.32.0", c, True, "RELEASE-PATH"),
        ("git tag -a v1 -m msg (deny)", "git tag -a v0.32.0 -m 'release'", c, True, None),
        ("git tag -f v1 sha (deny)", "git tag -f v0.32.0 abc123", c, True, None),
        ("git tag -d v1 (deny)", "git tag -d v0.32.0", c, True, "deletes"),
        ("git tag --delete v1 (deny)", "git tag --delete v0.32.0", c, True, None),
        ("git tag -s v1 in a chain (deny)", "git fetch && git tag -s v1.0.0 -m x", c, True, None),
        ("git -C sub tag v1 (deny)", "git -C sub tag v1", c, True, None),
        ("git tag -am bundle (deny)", "git tag -am 'Release' v0.32.0", c, True, None),
        ("git tag -sm bundle (deny)", "git tag -sm 'Release' v0.32.0", c, True, None),
        ("git tag -m glued, value has l (deny)", "git tag -mrelease v0.32.0", c, True, None),
        ("git tag -ln3 list with pattern (silent)", "git tag -ln3 'v*'", c, False, None),
        ("git tag non-v name (silent)", "git tag keep/wip wip", c, False, None),
        ("git tag new pointing at v1 (silent: the name is not v*)", "git tag keep/x v0.31.0", c, False, None),
        ("git tag -l (silent)", "git tag -l 'v*'", c, False, None),
        ("git tag --list (silent)", "git tag --list", c, False, None),
        ("git tag bare (silent)", "git tag", c, False, None),
        ("git tag -v v1 (silent: verify)", "git tag -v v0.31.0", c, False, None),
        ("git tag --contains (silent)", "git tag --contains HEAD", c, False, None),
        ("git tag -n5 (silent)", "git tag -n5", c, False, None),
        ("git push origin v1 (deny)", "git push origin v0.32.0", c, True, "pushes the release tag"),
        ("git push origin refs/tags/v1 (deny)", "git push origin refs/tags/v0.32.0", c, True, None),
        ("git push origin HEAD:refs/tags/v1 (deny)", "git push origin HEAD:refs/tags/v1", c, True, None),
        ("git push origin tag v1 (deny)", "git push origin tag v0.32.0", c, True, None),
        ("git push origin :v1 (deny: delete)", "git push origin :v0.32.0", c, True, None),
        ("git push --delete origin v1 (deny)", "git push --delete origin v0.32.0", c, True, None),
        ("git push +v1 force (deny)", "git push origin +v0.32.0", c, True, None),
        ("git push --tags (deny)", "git push --tags", c, True, "in bulk"),
        ("git push --follow-tags (deny)", "git push --follow-tags origin main", c, True, None),
        ("git push --mirror (deny)", "git push --mirror backup", c, True, None),
        ("git push refs/tags/* glob (deny)", "git push origin 'refs/tags/*'", c, True, None),
        ("git push --repo=origin v1 (deny)", "git push --repo=origin v0.32.0", c, True, None),
        ("git push --repo origin v1 (deny)", "git push --repo origin v0.32.0", c, True, None),
        ("git push branch (silent)", "git push -u origin release-readiness/release-env", c, False, None),
        ("git push v-word branch (silent: not version-shaped)", "git push -u origin vllm-tool", c, False, None),
        ("git push tags/v1 short form (deny)", "git push origin tags/v0.32.0", c, True, None),
        ("git push refs/* glob (deny)", "git push origin 'refs/*'", c, True, None),
        ("git push +refs/*:refs/* (deny)", "git push origin '+refs/*:refs/*'", c, True, None),
        ("git push refs/heads/* glob (silent: no tags)", "git push origin 'refs/heads/*'", c, False, None),
        ("git tag non-version v-word (deny: any v* tag)", "git tag vfoo abc123", c, True, None),
        ("git push HEAD:v-word branch (silent)", "git push origin HEAD:vendor-bump", c, False, None),
        ("git push non-v tag (silent)", "git push origin keep/wip", c, False, None),
        ("gh release create (deny)", "gh release create v0.32.0 --draft", c, True, "gh release create"),
        ("gh release edit publish (deny)", "gh release edit v0.32.0 --draft=false", c, True, None),
        ("gh release upload --clobber (deny)", "gh release upload v0.32.0 latest.json --clobber", c, True, None),
        ("gh release delete-asset (deny)", "gh release delete-asset v0.32.0 latest.json", c, True, None),
        ("gh release delete (deny)", "gh release delete v0.32.0 -y", c, True, None),
        # docs/build/release.md §0's probe, verbatim: refused, and harmless if not.
        ("release.md §0 probe (deny)", "gh release delete v0.0.0-no-such-release --yes", c, True, "RELEASE-PATH"),
        ("gh release -R o/r create (deny)", "gh release -R o/r create v1", c, True, None),
        ("env-wrapped gh release create (deny)", "GH_REPO=o/r command gh release create v1", c, True, None),
        ("gh release view (silent)", "gh release view v0.31.0", c, False, None),
        ("gh release list (silent)", "gh release list --json tagName,isDraft", c, False, None),
        ("gh release download (silent)", "gh release download v0.31.0 --dir out", c, False, None),
        ("gh release --help (silent)", "gh release --help", c, False, None),
        ("gh api -X PATCH releases/id (deny)", "gh api -X PATCH repos/o/r/releases/123 -F draft=false", c, True, "PATCH"),
        ("gh api implicit POST -f (deny)", "gh api repos/o/r/releases -f tag_name=v1", c, True, "POST"),
        ("gh api implicit POST --input (deny)", "gh api repos/o/r/releases/1/assets --input a.bin", c, True, None),
        ("gh api --method=DELETE asset (deny)", "gh api --method=DELETE repos/o/r/releases/assets/9", c, True, None),
        ("gh api -XDELETE glued (deny)", "gh api -XDELETE /repos/o/r/releases/9", c, True, None),
        ("gh api {owner}/{repo} placeholder POST (deny)", "gh api repos/{owner}/{repo}/releases -f tag_name=v1", c, True, None),
        ("gh api approve pending deployment (deny)",
         "gh api repos/o/r/actions/runs/42/pending_deployments -f state=approved -F 'environment_ids[]=7'", c, True, "deployment"),
        ("gh api /graphql approveDeployments (deny)",
         "gh api /graphql -f query='mutation { approveDeployments(input: {}) { clientMutationId } }'", c, True, None),
        ("gh api https graphql approveDeployments (deny)",
         "gh api https://api.github.com/graphql -f query='mutation { approveDeployments(input: {}) { x } }'", c, True, None),
        ("gh api graphql createRef refs/tags/v1 (deny)",
         "gh api graphql -f query='mutation { createRef(input: {name: \"refs/tags/v0.32.0\"}) { x } }'", c, True, "tag ref"),
        ("gh api graphql createRef branch (silent)",
         "gh api graphql -f query='mutation { createRef(input: {name: \"refs/heads/wip\"}) { x } }'", c, False, None),
        ("gh api graphql query (silent)", "gh api graphql -f query='{ viewer { login } }'", c, False, None),
        ("gh api graphql updateRef by refId (deny)",
         "gh api graphql -f query='mutation { updateRef(input: {refId: \"REF_x\", oid: \"abc\", force: true}) { x } }'", c, True, None),
        ("gh api graphql updateRefs batch (deny)",
         "gh api graphql -f query='mutation { updateRefs(input: {refUpdates: [{name: \"refs/tags/v1.0.0\"}]}) { x } }'", c, True, None),
        ("gh api graphql deleteRef (deny)",
         "gh api graphql -f query='mutation { deleteRef(input: {refId: \"REF_x\"}) { x } }'", c, True, None),
        ("gh api graphql updateRepositoryRuleset (deny)",
         "gh api graphql -f query='mutation { updateRepositoryRuleset(input: {repositoryRulesetId: \"RRS_x\", enforcement: DISABLED}) { x } }'", c, True, "release settings"),
        ("gh api graphql deleteEnvironment (deny)",
         "gh api graphql -f query='mutation { deleteEnvironment(input: {id: \"EN_x\"}) { x } }'", c, True, None),
        ("gh api graphql ruleset query (silent)",
         "gh api graphql -f query='{ repository(owner: \"o\", name: \"r\") { rulesets(first: 5) { nodes { name } } } }'", c, False, None),
        ("gh release verify (silent)", "gh release verify v0.31.0", c, False, None),
        ("gh release verify-asset (silent)", "gh release verify-asset v0.31.0 Proxenos.dmg", c, False, None),
        ("git push origin tag v-word (deny)", "git push origin tag vnext", c, True, None),
        ("git tag --trailer value (silent)", "git tag -a --trailer v1 keep/x -m m", c, False, None),
        ("gh variable get (silent)", "gh variable get X", c, False, None),
        ("gh api DELETE org ruleset (deny)", "gh api -X DELETE orgs/o/rulesets/3", c, True, None),
        ("gh api graphql approveDeployments (deny)",
         "gh api graphql -f query='mutation { approveDeployments(input: {}) { clientMutationId } }'", c, True, None),
        ("curl POST pending_deployments (deny)",
         "curl -X POST https://api.github.com/repos/o/r/actions/runs/42/pending_deployments -d '{}'", c, True, None),
        ("gh api POST git/refs refs/tags/v1 (deny)",
         "gh api repos/o/r/git/refs -f ref=refs/tags/v0.32.0 -f sha=abc", c, True, "tag ref"),
        ("gh api PATCH git/refs/tags/v1 (deny)",
         "gh api -X PATCH repos/o/r/git/refs/tags/v0.32.0 -f sha=abc -F force=true", c, True, None),
        ("gh api DELETE git/refs/tags/v1 (deny)",
         "gh api -X DELETE repos/o/r/git/refs/tags/v0.32.0", c, True, None),
        ("gh api POST git/refs branch (silent)",
         "gh api repos/o/r/git/refs -f ref=refs/heads/wip -f sha=abc", c, False, None),
        ("gh api GET git/refs/tags/v1 (silent)", "gh api repos/o/r/git/refs/tags/v0.31.0", c, False, None),
        ("gh api uploads host asset POST (deny)",
         "gh api -X POST 'https://uploads.github.com/repos/o/r/releases/1/assets?name=latest.json' --input latest.json",
         c, True, "writes a Release"),
        # release settings (rr-release-env-10): writes refused, reads pass
        ("gh api PUT ruleset (deny)", "gh api -X PUT repos/o/r/rulesets/7 --input off.json", c, True, "release settings"),
        ("gh api DELETE ruleset (deny)", "gh api -X DELETE repos/o/r/rulesets/7", c, True, None),
        ("gh api POST ruleset implicit (deny)", "gh api repos/o/r/rulesets -f name=x", c, True, None),
        ("gh api PUT environment (deny)", "gh api -X PUT repos/o/r/environments/desktop-release --input env.json", c, True, None),
        ("gh api DELETE env branch policy (deny)",
         "gh api -X DELETE repos/o/r/environments/desktop-release/deployment-branch-policies/3", c, True, None),
        ("gh api PUT env secret (deny)", "gh api -X PUT repos/o/r/environments/desktop-release/secrets/TAURI_SIGNING_PRIVATE_KEY -f encrypted_value=x -f key_id=1", c, True, None),
        ("gh api PUT repo secret (deny)", "gh api -X PUT repos/o/r/actions/secrets/APPLE_ID -f encrypted_value=x", c, True, None),
        ("gh api POST repo variable (deny)", "gh api repos/o/r/actions/variables -f name=X -f value=1", c, True, None),
        ("gh api PUT org secret (deny)", "gh api -X PUT orgs/o/actions/secrets/APPLE_ID -f encrypted_value=x", c, True, None),
        ("gh api PATCH org variable (deny)", "gh api -X PATCH orgs/o/actions/variables/X -f value=2", c, True, None),
        ("gh secret set --env (deny)", "gh secret set --env desktop-release TAURI_SIGNING_PRIVATE_KEY < key", c, True, "gh secret set"),
        ("gh secret delete (deny)", "gh secret delete APPLE_ID", c, True, None),
        ("gh secret set -R (deny)", "gh secret -R o/r set APPLE_ID --body x", c, True, None),
        ("gh variable set (deny)", "gh variable set X --body 1", c, True, None),
        ("gh variable delete (deny)", "gh variable delete X", c, True, None),
        ("gh secret list (silent)", "gh secret list", c, False, None),
        ("gh secret list --env (silent)", "gh secret list --env desktop-release", c, False, None),
        ("gh variable list (silent)", "gh variable list", c, False, None),
        ("gh ruleset view (silent)", "gh ruleset view 7", c, False, None),
        ("gh ruleset check (silent)", "gh ruleset check main", c, False, None),
        ("gh api GET rulesets (silent)", "gh api repos/o/r/rulesets", c, False, None),
        ("gh api GET environment (silent)", "gh api repos/o/r/environments/desktop-release", c, False, None),
        ("gh api GET env secrets (silent)", "gh api repos/o/r/environments/desktop-release/secrets", c, False, None),
        ("gh api GET repo secrets (silent)", "gh api repos/o/r/actions/secrets", c, False, None),
        ("gh api GET repo variables (silent)", "gh api repos/o/r/actions/variables", c, False, None),
        ("gh api GET org secrets (silent)", "gh api orgs/o/actions/secrets", c, False, None),
        ("gh api GET org-secrets for repo (silent)", "gh api repos/o/r/actions/organization-secrets --jq '.secrets[].name'", c, False, None),
        ("gh api POST actions/runs rerun (silent: not settings)", "gh api -X POST repos/o/r/actions/runs/42/rerun", c, False, None),
        # #819 round 1: f1 (shell variables), f8 (GHES), f3 (other HTTP clients)
        ("git push v$V (deny)", 'V=0.32.0; git push origin "v$V"', c, True, None),
        ("git push refs/tags/$TAG (deny)", 'git push origin "refs/tags/$TAG"', c, True, None),
        ("git push tags/${T} (deny)", 'git push origin "tags/${T}"', c, True, None),
        ("gh api git/refs ref=refs/tags/$TAG (deny)", 'gh api repos/o/r/git/refs -f ref="refs/tags/$TAG" -f sha=abc', c, True, None),
        ("git push \"$BRANCH\" (silent: the stated known miss)", 'git push -u origin "$BRANCH"', c, False, None),
        ("gh api GHES releases PATCH (deny)", "gh api -X PATCH https://ghe.example/api/v3/repos/o/r/releases/1 -F draft=false", c, True, None),
        ("gh api GHES releases GET (silent)", "gh api https://ghe.example/api/v3/repos/o/r/releases", c, False, None),
        ("curl PATCH release publish (deny)",
         "curl -X PATCH -H \"Authorization: token $(gh auth token)\" https://api.github.com/repos/o/r/releases/123 -d '{\"draft\":false}'", c, True, "gh api"),
        ("curl POST git/refs tag (deny)", "curl -X POST https://api.github.com/repos/o/r/git/refs -d '{\"ref\":\"refs/tags/v1\"}'", c, True, None),
        ("curl upload asset (deny)", "curl --data-binary @latest.json 'https://uploads.github.com/repos/o/r/releases/1/assets?name=latest.json'", c, True, None),
        ("wget POST rulesets (deny)", "wget --method=PUT https://api.github.com/repos/o/r/rulesets/7", c, True, None),
        ("http PUT env secret (deny)", "http PUT https://api.github.com/repos/o/r/environments/desktop-release/secrets/X", c, True, None),
        ("curl GHES releases (deny)", "curl https://ghe.example/api/v3/repos/o/r/releases", c, True, None),
        ("curl graphql updateRef (deny)",
         "curl -X POST https://api.github.com/graphql -d '{\"query\":\"mutation { updateRef(input: {}) { x } }\"}'", c, True, None),
        ("curl GET release read (deny: reads use gh api)", "curl https://api.github.com/repos/o/r/releases/latest", c, True, "gh api"),
        ("curl issues API (silent)", "curl https://api.github.com/repos/o/r/issues", c, False, None),
        ("curl non-GitHub releases page (silent)", "curl https://example.com/project/releases/", c, False, None),
        # #819 delta: d2, d3, d6, d7, d9
        ("git push origin tag \"$T\" (deny)", 'T=v0.32.0; git push origin tag "$T"', c, True, None),
        ("gh api PATCH git/refs/tags/$TAG (deny)", 'gh api -X PATCH "repos/o/r/git/refs/tags/$TAG" -f sha=abc -F force=true', c, True, None),
        ("gh api DELETE git/refs/tags/$TAG (deny)", 'gh api -X DELETE "repos/o/r/git/refs/tags/$TAG"', c, True, None),
        ("curl :443 release publish (deny)", "curl -X PATCH https://api.github.com:443/repos/o/r/releases/1 -d '{}'", c, True, None),
        ("curl uppercase host tag ref (deny)", "curl -X POST https://API.GITHUB.COM/repos/o/r/git/refs -d '{}'", c, True, None),
        # #819 scoped review: h2 (the numeric-id repo path)
        ("curl POST repositories/<id>/releases (deny)",
         "curl -X POST https://api.github.com/repositories/123456/releases -d '{}'", c, True, None),
        ("gh api POST repositories/<id>/releases (deny)",
         "gh api repositories/123456/releases -f tag_name=v1", c, True, None),
        ("gh api DELETE repositories/<id> env (deny)",
         "gh api -X DELETE repositories/123456/environments/desktop-release", c, True, None),
        ("gh api GET repositories/<id>/releases (silent)", "gh api repositories/123456/releases", c, False, None),
        ("curl repo named releases (silent)", "curl https://api.github.com/repos/acme/releases/issues", c, False, None),
        ("curl owner named environments (silent)", "curl https://api.github.com/repos/environments/x/pulls", c, False, None),
        ("curl graphql branch createRef (silent)",
         "curl -X POST https://api.github.com/graphql -d '{\"query\":\"mutation { createRef(input: {name: \\\"refs/heads/feat\\\"}) { x } }\"}'", c, False, None),
        ("curl graphql tag createRef (deny, with the gh api hint)",
         "curl -X POST https://api.github.com/graphql -d '{\"query\":\"mutation { createRef(input: {name: \\\"refs/tags/v1\\\"}) { x } }\"}'", c, True, "gh api graphql"),
        ("curl graphql query (silent)", "curl -X POST https://api.github.com/graphql -d '{\"query\":\"{ viewer { login } }\"}'", c, False, None),
        ("gh api releases GET (silent)", "gh api repos/o/r/releases", c, False, None),
        ("gh api releases -X GET with -f (silent: explicit GET)", "gh api -X GET repos/o/r/releases -f per_page=5", c, False, None),
        ("gh api releases --jq (silent)", "gh api repos/o/r/releases/latest --jq .tag_name", c, False, None),
        ("gh api pending_deployments GET (silent)", "gh api repos/o/r/actions/runs/42/pending_deployments", c, False, None),
        ("gh api POST elsewhere (silent)", "gh api repos/o/r/issues -f title=x", c, False, None),
        ("gh pr create (silent)", "gh pr create --title x --body y", c, False, None),
        ("echo mention of gh release create (silent)", "echo 'later: gh release create v1'", c, False, None),
        ("heredoc mention of git tag v1 (silent)", "cat > /dev/null <<'EOF'\ngit tag v1\nEOF", c, False, None),
        # shellsplit.strip_heredocs (headless-fixer round 1): no delimiter is
        # queued inside quotes, a comment or arithmetic, and a body whose
        # terminator never comes is checked as commands.
        ("<< inside double quotes, then reset, dirty (deny)", 'echo "<<X"\ngit reset --hard', d, True, None),
        ("<< inside single quotes, reset, X line, dirty (deny)", "echo '<<X'\ngit reset --hard\nX", d, True, None),
        ("<<X mid single-quoted text, reset, X line, dirty (deny)", "echo 'a <<X b'\ngit reset --hard\nX", d, True, None),
        ("<<X mid double-quoted text, reset, X line, dirty (deny)", 'echo "a <<X b"\ngit reset --hard\nX', d, True, None),
        ("<< inside $((..)), then reset, dirty (deny)", "echo $((1<<2))\ngit reset --hard", d, True, None),
        ("<< inside $((..)) with a matching line, dirty (deny)", "echo $((1<<X))\ngit reset --hard\nX))", d, True, None),
        ("<< inside $((..)), word then space, X line, dirty (deny)", "echo $((1<<X ))\ngit reset --hard\nX", d, True, None),
        ("<< inside a comment, reset, X line, dirty (deny)", "ls # <<X\ngit reset --hard\nX", d, True, None),
        ("<<< here-string, then reset, dirty (deny)", "cat <<< x\ngit reset --hard", d, True, None),
        ("heredoc with no terminator, dirty (deny: checked)", "cat <<EOF\ngit reset --hard", d, True, None),
        ("two heredocs on one line, dirty (silent)",
         "cat <<A <<'B'\ngit reset --hard\nA\ngit clean -ffdx\nB\necho done", d, False, None),
        # The delimiter is the word after quote removal, as bash reads it:
        # 'E'"O"F is EOF, so the E line is body and the reset never runs.
        ("partly quoted delimiter 'E'\"O\"F, reset in its body, dirty (silent)",
         "cat <<'E'\"O\"F\nE\ngit reset --hard\nEOF\necho done", d, False, None),
        ("partly quoted delimiter 'E'\"O\"F, reset after it, dirty (deny)",
         "cat <<'E'\"O\"F\nE\nEOF\ngit reset --hard", d, True, None),
        # Round 2: $'..' (\' does not close it), ${..}, and where # starts a comment.
        ("<< inside ${..}, reset, X} line, dirty (deny)", "echo ${v#<<X}\ngit reset --hard\nX}", d, True, None),
        ("<< after a $'\\' quote, reset, X line, dirty (deny)",
         "echo $'\\' <<X ' #'\ngit reset --hard\nX", d, True, None),
        ("<< in a comment after (, reset, X line, dirty (deny)", "(#<<X\ngit reset --hard\nX\n)", d, True, None),
        ("heredoc after $(..)#, reset in its body, dirty (silent)",
         "echo $(true)# <<X\ngit reset --hard\nX\necho done", d, False, None),
        ("heredoc after a $'..' quote, reset in its body, dirty (silent)",
         "echo $'x' <<X\ngit reset --hard\nX\necho done", d, False, None),
        # The PR's review (rr-hf-review1-triage-1): a $( inside a double quote
        # opens an unquoted context, so its heredoc body drops as a unit and a
        # quote in the body stays out of the outer quote state.
        ("\"$(cat <<'EOF'..)\" body with a \" line, then a reset line, dirty (silent)",
         "git commit -m \"$(cat <<'EOF'\nx\"\ngit reset --hard was the cause\nEOF\n)\"", d, False, None),
        ("\"$(cat <<'EOF'..)\" body with a \" line, reset after it, dirty (deny)",
         "git commit -m \"$(cat <<'EOF'\nx\"\nEOF\n)\"\ngit reset --hard", d, True, None),
        # env -C and sudo -D run git in their directory (rr-hf-review1-triage-1).
        ("env -C <clean> reset --hard from a dirty cwd (silent)",
         "env -C %s git reset --hard" % clean, d, False, None),
        ("env -C <dirty> reset --hard from a clean cwd (deny)",
         "env -C %s git reset --hard" % dirty, c, True, None),
        ("env --chdir <dirty> reset --hard from a clean cwd (deny)",
         "env --chdir %s git reset --hard" % dirty, c, True, None),
        ("env --chdir=<dirty> reset --hard from a clean cwd (deny)",
         "env --chdir=%s git reset --hard" % dirty, c, True, None),
        ("env -u X -C <dirty> reset --hard from a clean cwd (deny)",
         "env -u X -C %s git reset --hard" % dirty, c, True, None),
        ("sudo -D <dirty> reset --hard from a clean cwd (deny)",
         "sudo -D %s git reset --hard" % dirty, c, True, None),
        ("sudo --chdir=<dirty> reset --hard from a clean cwd (deny)",
         "sudo --chdir=%s git reset --hard" % dirty, c, True, None),
        ("env -C . reset --hard, dirty (deny)", "env -C . git reset --hard", d, True, None),
        ("env -C nonexistent reset --hard, dirty (silent: fail open)",
         "env -C /nonexistent-dir-xyz git reset --hard", d, False, None),
        ("env -C \"$D\" reset --hard, dirty (silent: directory unknown)",
         'env -C "$D" git reset --hard', d, False, None),
    ]


def run_tests():
    import shutil
    import tempfile
    root = tempfile.mkdtemp(prefix="git-guard-")
    failures = 0
    try:
        dirty = os.path.join(root, "dirty")
        clean = os.path.join(root, "clean")
        _make_repo(dirty, dirty=True)
        _make_repo(clean, dirty=False)
        repos = {"DIRTY": dirty, "CLEAN": clean}
        for name, cmd, repo, expect_deny, must in _fixtures(dirty, clean):
            hook_input = {"tool_name": "Bash", "cwd": repos[repo],
                          "tool_input": {"command": cmd}}
            reason = check(hook_input)
            ok = (reason is not None) == expect_deny
            if ok and reason is not None:
                envelope = json.loads(json.dumps({"hookSpecificOutput": {
                    "hookEventName": "PreToolUse", "permissionDecision": "deny",
                    "permissionDecisionReason": reason}}))
                ok = (envelope["hookSpecificOutput"]["permissionDecision"] == "deny"
                      and ("! git" in reason or "! <the command>" in reason))
                if ok and must:
                    ok = must in reason
            print("{} {}".format("PASS" if ok else "FAIL", name))
            if not ok:
                failures += 1
                print("     denied={} expected deny={}".format(reason is not None, expect_deny))
                if reason:
                    print("     reason: {}".format(reason))
        # Tree intact: the checks themselves never mutate.
        edited = open(os.path.join(dirty, "a.txt")).read()
        if "edited again" not in edited:
            print("FAIL fixture repo mutated by the checks")
            failures += 1
        else:
            print("PASS fixture repos untouched by the checks")
        # Non-Bash / malformed input never denies.
        for name, hook_input in [
            ("missing tool_name (silent)", {"tool_input": {"command": "git reset --hard"}, "cwd": dirty}),
            ("Edit tool (silent)", {"tool_name": "Edit", "tool_input": {"file_path": "x"}, "cwd": dirty}),
            ("cwd not a repo (silent)", {"tool_name": "Bash", "cwd": root, "tool_input": {"command": "git reset --hard"}}),
            ("cwd missing key (silent, no crash)", {"tool_name": "Bash", "tool_input": {"command": "git status"}}),
        ]:
            r = check(hook_input)
            print("{} {}".format("PASS" if r is None else "FAIL", name))
            failures += r is not None
        # --global dedup: a project that ships this file makes the user-scope
        # entry exit before reading stdin; one that does not lets it run.
        me = os.path.abspath(__file__)
        ships = os.path.join(root, "ships", ".claude", "hooks")
        os.makedirs(ships)
        shutil.copy(me, os.path.join(ships, HOOK_BASENAME))
        shutil.copy(os.path.join(os.path.dirname(me), "shellsplit.py"), ships)
        payload = json.dumps({"tool_name": "Bash", "cwd": dirty,
                              "tool_input": {"command": "git reset --hard"}})
        for name, project, expect_out in [
            ("--global with project copy present (silent: dedup)", os.path.join(root, "ships"), False),
            ("--global with no project copy (deny)", os.path.join(root, "bare"), True),
        ]:
            env = dict(os.environ, CLAUDE_PROJECT_DIR=project)
            r = subprocess.run([sys.executable, me, "--global"], input=payload,
                               capture_output=True, text=True, env=env)
            got = '"deny"' in r.stdout
            ok = r.returncode == 0 and got == expect_out
            print("{} {}".format("PASS" if ok else "FAIL", name))
            failures += not ok
        # The release-path rules fire in both scopes (rr-release-env-1 Q2):
        # the user-scope copy in another repo refuses `gh release create` too.
        payload = json.dumps({"tool_name": "Bash", "cwd": clean,
                              "tool_input": {"command": "gh release create v1"}})
        v1 = os.path.join(root, "v1", ".claude", "hooks")
        os.makedirs(v1)
        with open(me) as src, open(os.path.join(v1, HOOK_BASENAME), "w") as dst:
            dst.write(re.sub(r"(?m)^RELEASE_RULES_VERSION = \d+", "RELEASE_RULES_VERSION = 1", src.read()))
        lower = os.path.join(root, "lower", ".claude", "hooks")
        os.makedirs(lower)
        with open(me) as src, open(os.path.join(lower, HOOK_BASENAME), "w") as dst:
            dst.write(re.sub(r"(?m)^RELEASE_RULES_VERSION = \d+", "RELEASE_RULES_VERSION = 0", src.read()))
        old = os.path.join(root, "old", ".claude", "hooks")
        os.makedirs(old)
        with open(me) as src, open(os.path.join(old, HOOK_BASENAME), "w") as dst:
            dst.write(src.read().replace(RELEASE_RULES_MARKER, "PRE_RELEASE_RULES"))
        for name, args, expect_out, project in [
            ("release rule, repo scope (deny)", [], True, "bare"),
            ("release rule, --global with no project copy (deny)", ["--global"], True, "bare"),
            ("release rule, --global over an OLD project copy (deny: #819 f2)", ["--global"], True, "old"),
            ("release rule, --global over a LOWER-version project copy (deny: #819 d1)", ["--global"], True, "lower"),
            ("release rule, --global over a VERSION-1 project copy (deny: #819 h1)", ["--global"], True, "v1"),
            ("release rule, --global over a current project copy (silent: dedup)", ["--global"], False, "ships"),
        ]:
            env = dict(os.environ, CLAUDE_PROJECT_DIR=os.path.join(root, project))
            r = subprocess.run([sys.executable, me] + args, input=payload,
                               capture_output=True, text=True, env=env)
            got = '"deny"' in r.stdout
            ok = r.returncode == 0 and got == expect_out
            print("{} {}".format("PASS" if ok else "FAIL", name))
            failures += not ok
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("{} failure(s)".format(failures))
    return 1 if failures else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "--test":
        sys.exit(run_tests())
    sys.exit(main(sys.argv[1:]))
