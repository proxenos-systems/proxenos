#!/usr/bin/env bash
# Client matrix driver (future/0214 Acceptance 3). Usage: run_matrix.sh <outdir>
# Runs each client through stub_proxy.py once per refusal shape; records the
# client's full output, exit code and how many CONNECTs it sent.
set -u
here="$(cd "$(dirname "$0")" && pwd)"
out="${1:?outdir}"
mkdir -p "$out"
work="$(mktemp -d)"
summary="$out/summary.tsv"
printf 'variant\tclient\texit\tconnects\treason_shown\tbody_shown\tlast_line\n' >"$summary"

run_client() {
  local client="$1"
  case "$client" in
    curl) curl -sS https://example.com/ -o /dev/null ;;
    curl-v) curl -sSv https://example.com/ -o /dev/null ;;
    git) GIT_TERMINAL_PROMPT=0 git ls-remote https://github.com/octocat/Hello-World ;;
    npm) npm view lodash version --fetch-retries=0 --cache "$work/npm-cache" ;;
    pip) python3 -m pip download --no-deps --retries 0 --timeout 15 -d "$work/pip" requests ;;
    cargo)
      cg="$(mktemp -d "$work/cg.XXXX")" && mkdir -p "$cg/src" && echo 'fn main(){}' >"$cg/src/main.rs"
      printf '[package]\nname="m"\nversion="0.1.0"\nedition="2021"\n[dependencies]\nserde="1"\n' >"$cg/Cargo.toml"
      (cd "$cg" && CARGO_HOME="$work/cargo-home" CARGO_NET_RETRY=0 cargo generate-lockfile) ;;
    go)
      gm="$(mktemp -d "$work/gm.XXXX")" && printf 'module m\n\ngo 1.21\n' >"$gm/go.mod"
      (cd "$gm" && GOMODCACHE="$work/gomod" GOPATH="$work/gopath" GOPROXY=https://proxy.golang.org GOSUMDB=off GOTOOLCHAIN=local go mod download golang.org/x/text@v0.14.0) ;;
  esac
}

port=3200
for variant in ${VARIANTS:-v0 v1 v2 v3 v4 v5}; do
  port=$((port + 1))
  log="$work/connects-$variant.log"
  : >"$log"
  python3 "$here/stub_proxy.py" "$port" "$variant" "$log" &
  stub=$!
  sleep 0.5
  for client in curl curl-v git npm pip cargo go; do
    if [ "$client" != curl ] && [ "$client" != curl-v ] && ! command -v "${client}" >/dev/null 2>&1 && [ "$client" != pip ]; then
      continue
    fi
    before=$(wc -l <"$log")
    f="$out/$variant-$client.txt"
    proxy="http://127.0.0.1:$port"
    env HTTPS_PROXY="$proxy" https_proxy="$proxy" HTTP_PROXY="$proxy" http_proxy="$proxy" \
      ALL_PROXY= all_proxy= NO_PROXY= no_proxy= \
      timeout 90 bash -c "$(declare -f run_client); work='$work'; run_client $client" >"$f" 2>&1
    code=$?
    after=$(wc -l <"$log")
    if [ "$variant" = v4 ]; then phrase=dns_resolution_failed; else phrase=destination_not_in_policy; fi
    reason=no; grep -q "$phrase" "$f" && reason=yes
    body=no; grep -q MARKER_BODY "$f" && body=yes
    last=$(grep -v '^\s*$' "$f" | tail -1 | tr '\t' ' ' | cut -c1-200)
    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$variant" "$client" "$code" "$((after - before))" "$reason" "$body" "$last" >>"$summary"
  done
  kill "$stub" 2>/dev/null
  wait "$stub" 2>/dev/null
done
echo "done: $summary"
