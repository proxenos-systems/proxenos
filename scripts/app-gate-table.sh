#!/usr/bin/env bash
# Exercise the real gate.sh app tier in a throwaway tree with fake cargo and a
# fake podman. No Rust build, no container: fake cargo answers only the app
# tier's three calls, and fake podman runs the payload the way real podman
# does, under a clean env holding only its `-e` vars — so a RUSTDOCFLAGS the
# shim stops forwarding reaches the fake `cargo doc` unset and fails the row.
# Pins the routing: with no trigger the shim is a plain exec, with either
# trigger (the gate's PROXENOS_CI_APP_CONTAINER, Actions' self-hosted) every
# cargo step runs in the container AND says so, a failing step still fails the
# gate, and bindings drift is caught — changed OR new, by `git status` in a
# checkout and by a snapshot compare in a tree with no .git (remote-gate's
# synced copy). Registered in panoptest.toml.
set -uo pipefail
cd "$(dirname "$0")/.."
src="$PWD"

table_tmp="$(mktemp -d)"
trap 'rm -rf "$table_tmp"' EXIT
mkdir -p "$table_tmp/bin" "$table_tmp/home"
calls="$table_tmp/calls"

cat >"$table_tmp/bin/cargo" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "$*" in
  'clippy -p proxenos-app --features desktop --all-targets -- -D warnings')
    echo "clippy $(pwd -P)" >>"$FAKE_CALLS" ;;
  'nextest run -p proxenos-app --features desktop')
    echo "nextest $(pwd -P)" >>"$FAKE_CALLS"
    case "$FAKE_REGEN" in
      same) cp app/src/lib/bindings/A.ts app/src/lib/bindings/A.ts.tmp
            mv app/src/lib/bindings/A.ts.tmp app/src/lib/bindings/A.ts ;;
      changed) echo 'export type Extra = string;' >>app/src/lib/bindings/A.ts ;;
      new) echo 'export type C = number;' >app/src/lib/bindings/C.ts ;;
    esac
    exit "$FAKE_NEXTEST_EXIT" ;;
  'doc --no-deps -p proxenos-app --features desktop')
    echo "doc $(pwd -P)" >>"$FAKE_CALLS"
    if [ "${RUSTDOCFLAGS:-}" != '-D warnings' ]; then
      echo "fake cargo doc: RUSTDOCFLAGS='${RUSTDOCFLAGS:-}' (the -D warnings was lost)" >&2
      exit 98
    fi ;;
  *) echo "fake cargo: unexpected call: $*" >&2; exit 99 ;;
esac
EOF
# `image inspect` finds no image, so the shim's build path runs too.
cat >"$table_tmp/bin/podman" <<'EOF'
#!/usr/bin/env bash
set -uo pipefail
case "${1:-}" in
  image) exit 1 ;;
  build) echo "podman-build" >>"$FAKE_CALLS"; exit 0 ;;
  run) shift ;;
  *) echo "fake podman: unexpected call: $*" >&2; exit 99 ;;
esac
envs=() workdir=""
while [ "$#" -gt 0 ]; do
  case "$1" in
    -e) envs+=("$2"); shift 2 ;;
    -w) workdir="$2"; shift 2 ;;
    -v|--ulimit|--security-opt) shift 2 ;;
    localhost/proxenos-ci-app:current) shift; break ;;
    *) shift ;;
  esac
done
echo "podman-run ${envs[*]}" >>"$FAKE_CALLS"
cd "$workdir" || exit 97
exec env -i PATH="$PATH" HOME="$HOME" FAKE_CALLS="$FAKE_CALLS" \
  FAKE_REGEN="$FAKE_REGEN" FAKE_NEXTEST_EXIT="$FAKE_NEXTEST_EXIT" \
  "${envs[@]}" "$@"
EOF
chmod +x "$table_tmp/bin/cargo" "$table_tmp/bin/podman"

# A tree holding exactly what the app tier touches; `git` makes it a checkout.
make_tree() {
  local tree="$table_tmp/tree-$1"
  rm -rf "$tree"
  mkdir -p "$tree/scripts" "$tree/app/src/lib/bindings"
  cp "$src/scripts/gate.sh" "$src/scripts/ci-app-exec.sh" "$tree/scripts/"
  cp -R "$src/scripts/ci-app-image" "$tree/scripts/"
  cp "$src/.bun-version" "$src/.bun-version.sha256" "$tree/"
  echo 'export type A = { id: string };' >"$tree/app/src/lib/bindings/A.ts"
  echo 'export type B = { n: number };' >"$tree/app/src/lib/bindings/B.ts"
  if [ "$2" = git ]; then
    git -C "$tree" init -q
    git -C "$tree" add -A
    git -C "$tree" -c user.name=table -c user.email=table@invalid \
      -c core.hooksPath=/dev/null -c commit.gpgsign=false commit -qm tree
  fi
  (cd "$tree" && pwd -P)
}

fails=0
# row <name> <trigger: none|knob|selfhosted> <tree: git|nogit> <regen> <nextest exit>
#     <expected gate exit> <expected drift line>
row() {
  local name="$1" trigger="$2" kind="$3" regen="$4" nextest_exit="$5" expected_exit="$6" drift="$7"
  local tree output status suffix="" want_runs=0 verdict=PASS runs step want
  tree="$(make_tree "$name" "$kind")"
  : >"$calls"
  local envs=(-u RUNNER_ENVIRONMENT -u PROXENOS_CI_APP_CONTAINER -u GITHUB_WORKSPACE
              -u RUNNER_NAME -u RUSTDOCFLAGS)
  case "$trigger" in
    knob) envs+=(PROXENOS_CI_APP_CONTAINER=1) ;;
    selfhosted) envs+=(RUNNER_ENVIRONMENT=self-hosted) ;;
  esac
  [ "$trigger" = none ] || { suffix=' [ci-app container]'; want_runs=3; }
  output="$(env "${envs[@]}" PATH="$table_tmp/bin:$PATH" HOME="$table_tmp/home" \
    FAKE_CALLS="$calls" FAKE_REGEN="$regen" FAKE_NEXTEST_EXIT="$nextest_exit" \
    "$tree/scripts/gate.sh" app 2>&1)"
  status=$?
  runs="$(grep -c '^podman-run' "$calls")"
  if [ "$status" -ne "$expected_exit" ]; then
    verdict="FAIL (exit $status, expected $expected_exit)"
  elif [ "$runs" -ne "$want_runs" ]; then
    verdict="FAIL ($runs podman runs, expected $want_runs)"
  elif [ "$want_runs" -gt 0 ] && ! grep -q '^podman-run .*RUSTDOCFLAGS=-D warnings' "$calls"; then
    verdict='FAIL (the doc step reached the container without RUSTDOCFLAGS)'
  elif [ "$(grep -c "^[a-z]* $tree\$" "$calls")" -ne 3 ]; then
    verdict='FAIL (a cargo step did not run in the tree root)'
  elif ! grep -Fqx -- "$drift" <<<"$output"; then
    verdict="FAIL (missing drift line: $drift)"
  elif ! grep -q '^SKIP  app (frontend): .*(platform-neutral: the Mac gate and CI.s app job run it)$' <<<"$output"; then
    verdict='FAIL (the frontend skip does not say where it runs)'
  fi
  if [ "$verdict" = PASS ]; then
    for step in clippy test doc; do
      want="PASS  app ($step desktop)$suffix"
      [ "$step" = test ] && [ "$nextest_exit" -ne 0 ] && want="FAIL  app (test desktop)$suffix"
      grep -Fqx -- "$want" <<<"$output" || verdict="FAIL (missing: $want)"
    done
  fi
  printf '%s  %s\n' "$verdict" "$name"
  if [ "$verdict" != PASS ]; then
    fails=$((fails + 1))
    printf '%s\n' "$output" | sed 's/^/    | /'
    sed 's/^/    calls: /' "$calls"
  fi
}

git_ok='PASS  app (bindings drift)'
git_red='FAIL  app (bindings drift)'
row host-exec              none       git same    0 0 "$git_ok"
row host-drift             none       git changed 0 1 "$git_red"
row host-new-binding       none       git new     0 1 "$git_red"
row knob-container         knob       git same    0 0 "$git_ok"
row self-hosted-container  selfhosted git same    0 0 "$git_ok"
row knob-failing-nextest   knob       git same    1 1 "$git_ok"
synced_ok='PASS  app (bindings drift vs synced tree)'
synced_red='FAIL  app (bindings drift vs synced tree)'
row synced-unchanged       knob       nogit same    0 0 "$synced_ok"
row synced-changed         knob       nogit changed 0 1 "$synced_red"
row synced-new-binding     knob       nogit new     0 1 "$synced_red"
row synced-host            none       nogit changed 0 1 "$synced_red"

if [ "$fails" -ne 0 ]; then
  echo "app-gate-table: $fails row(s) FAILED"
  exit 1
fi
echo 'app-gate-table: every row PASSED'
