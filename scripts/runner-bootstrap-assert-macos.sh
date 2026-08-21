#!/usr/bin/env bash
# Bootstrap assertions for a self-hosted macOS CI runner (hardening spec
# §4.4): fail LOUDLY if any capability the runner's labels advertise is
# dishonest, and confirm the credential-absence posture a dedicated runner
# box promises (§4.3/§3.6). Run at the start of every self-hosted macOS job
# (guarded on runner.environment) and by hand during provisioning.
#
# Design rules:
# - No silent skips (§3.3): every check either passes or FAILS the script.
#   Checks accumulate so one run reports the complete damage, then exit 1.
# - Non-interactive by construction: anything that could prompt or hang under
#   a headless runner session (`security`, `sudo`) runs under a watchdog and
#   a hang counts as a FAILURE — a probe that cannot answer is not a pass.
# - Two modes:
#     default   — toolchain, platform, virtualization availability, disk,
#                 credential ABSENCE, sudo posture. Cheap; per-job.
#     --avf     — additionally prove live AVF works IN THIS SESSION by
#                 running the gate's avf tier and asserting the canonical
#                 boot-exec-destroy e2e PASSED (the AVF tests self-skip on
#                 incapable hosts, so exit 0 alone proves nothing). Manual
#                 only until the runner carries the `avf` label; its verdict
#                 is the recorded input to claiming that label. The three
#                 causes worth distinguishing on failure: signing,
#                 entitlements, runner-session restrictions.
#
# Pins are the block below. Bumping one is a provisioning decision, not a
# drive-by edit: the pin exists so drift on the box is loud, not absorbed.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# --- Pins -------------------------------------------------------------------
EXPECTED_ARCH="arm64"
EXPECTED_MACOS_MAJOR="26"
PROTOC_MIN_MINOR="15"          # proto3 `optional` needs >= 3.15
WORK_MIN_GB="40"               # free space floor on the runner work volume
TMP_MIN_GB="10"                # free space floor on $TMPDIR
PROBE_TIMEOUT_SECS="20"        # watchdog for probes that could prompt/hang

# --- Reporting --------------------------------------------------------------
FAILURES=()
fail() {
    FAILURES+=("$1")
    if [ "${GITHUB_ACTIONS:-}" = "true" ]; then
        echo "::error::bootstrap-assert: $1"
    fi
    echo "FAIL: $1" >&2
}
ok() { echo "  ok: $1"; }

# Run a probe under a watchdog; a hang or prompt is a failure, not a wait.
# perl's alarm+exec because macOS ships no GNU timeout.
with_timeout() {
    perl -e 'alarm shift; exec @ARGV or exit 127' "$PROBE_TIMEOUT_SECS" "$@"
}

MODE="default"
[ "${1:-}" = "--avf" ] && MODE="avf"

echo "== runner-bootstrap-assert-macos ($MODE mode) =="

# --- Platform ---------------------------------------------------------------
arch="$(uname -m)"
[ "$arch" = "$EXPECTED_ARCH" ] \
    && ok "arch $arch" \
    || fail "arch is $arch, expected $EXPECTED_ARCH"

os_ver="$(sw_vers -productVersion)"
[ "${os_ver%%.*}" = "$EXPECTED_MACOS_MAJOR" ] \
    && ok "macOS $os_ver" \
    || fail "macOS major is ${os_ver%%.*} ($os_ver), pinned $EXPECTED_MACOS_MAJOR — if the box was upgraded on purpose, bump the pin in this script in the same change"

# --- Toolchain --------------------------------------------------------------
# The toolchain must match the repo's pin, not merely exist: a runner quietly
# on the wrong channel builds something CI never claims to have tested.
pinned_channel="$(sed -n 's/^channel = "\(.*\)"$/\1/p' "$REPO_ROOT/rust-toolchain.toml")"
if [ -z "$pinned_channel" ]; then
    fail "could not parse channel from rust-toolchain.toml"
elif active="$(cd "$REPO_ROOT" && rustup show active-toolchain 2>/dev/null)"; then
    case "$active" in
        "$pinned_channel"*) ok "rust $active" ;;
        *) fail "active rust toolchain is '$active', rust-toolchain.toml pins '$pinned_channel' (run: rustup toolchain install)" ;;
    esac
else
    fail "rustup missing or no active toolchain"
fi

if pv="$(protoc --version 2>/dev/null)"; then
    minor="$(printf '%s' "$pv" | sed -n 's/^libprotoc [0-9]*\.\([0-9]*\).*$/\1/p')"
    # libprotoc reports "libprotoc 2x.y" post-3.x versioning; any major
    # >= 21-era release is fine, the floor only bites on ancient 3.x.
    major="$(printf '%s' "$pv" | sed -n 's/^libprotoc \([0-9]*\)\..*$/\1/p')"
    if [ "${major:-0}" -gt 3 ] || { [ "${major:-0}" -eq 3 ] && [ "${minor:-0}" -ge "$PROTOC_MIN_MINOR" ]; }; then
        ok "$pv"
    else
        fail "protoc too old: $pv (need >= 3.$PROTOC_MIN_MINOR for proto3 optional)"
    fi
else
    fail "protoc not on PATH"
fi

if command -v brew >/dev/null 2>&1 && z3_prefix="$(brew --prefix z3 2>/dev/null)" && [ -d "$z3_prefix/lib" ]; then
    ok "z3 at $z3_prefix (proxenos-prover links the system solver)"
else
    fail "system z3 missing (brew --prefix z3 has no lib/) — proxenos-prover links it; the z3 crate's bundled feature is deliberately off"
fi

if nv="$(cargo nextest --version 2>/dev/null | head -1)"; then
    ok "$nv"
else
    fail "cargo-nextest not installed (the gate's test runner)"
fi

xc="$(xcode-select -p 2>/dev/null || true)"
case "$xc" in
    /Applications/Xcode.app/*) ok "xcode-select -> $xc" ;;
    *CommandLineTools*) fail "xcode-select points at the CLT ($xc) — fulla is provisioned to full Xcode (sudo xcode-select -s /Applications/Xcode.app)" ;;
    *) fail "xcode-select unresolved or unexpected: '$xc'" ;;
esac

# --- Virtualization availability --------------------------------------------
# Availability only; whether AVF actually WORKS under this session is the
# --avf mode's question, and the `avf` label may not be claimed on
# availability alone.
[ "$(sysctl -n kern.hv_support 2>/dev/null || echo 0)" = "1" ] \
    && ok "kern.hv_support" \
    || fail "kern.hv_support != 1 (no hypervisor support)"
[ -d /System/Library/Frameworks/Virtualization.framework ] \
    && ok "Virtualization.framework present" \
    || fail "Virtualization.framework missing"

# --- Disk -------------------------------------------------------------------
free_gb() { df -g "$1" 2>/dev/null | awk 'NR==2 {print $4}'; }
work_free="$(free_gb "$HOME")"
[ "${work_free:-0}" -ge "$WORK_MIN_GB" ] \
    && ok "work volume ${work_free}G free (floor ${WORK_MIN_GB}G)" \
    || fail "work volume has ${work_free:-?}G free, floor is ${WORK_MIN_GB}G — no eviction timer exists on this box yet; this floor is the only backstop"
tmp_free="$(free_gb "${TMPDIR:-/tmp}")"
[ "${tmp_free:-0}" -ge "$TMP_MIN_GB" ] \
    && ok "tmp ${tmp_free}G free (floor ${TMP_MIN_GB}G)" \
    || fail "tmp (${TMPDIR:-/tmp}) has ${tmp_free:-?}G free, floor is ${TMP_MIN_GB}G"

# --- Credential absence (§4.3 sweep, asserted every run) --------------------
[ ! -d /Applications/Bitwarden.app ] \
    && ok "no Bitwarden.app" \
    || fail "Bitwarden.app present — fulla is CI-only; Bitwarden came off at provisioning"
! command -v bw >/dev/null 2>&1 \
    && ok "no bw CLI" \
    || fail "bw CLI on PATH"

# Private keys, not ~/.ssh itself: known_hosts/config/authorized_keys are the
# box's own. Any file carrying a PEM/OpenSSH private-key header fails.
if [ -d "$HOME/.ssh" ] && priv="$(grep -rl -- "PRIVATE KEY" "$HOME/.ssh" 2>/dev/null)" && [ -n "$priv" ]; then
    fail "private key material under ~/.ssh: $(printf '%s' "$priv" | tr '\n' ' ')"
else
    ok "no private keys under ~/.ssh"
fi

for d in "$HOME/.aws" "$HOME/.config/gcloud" "$HOME/.azure"; do
    [ ! -d "$d" ] && ok "no ${d#"$HOME"/}" || fail "cloud credential dir present: $d"
done

# No gh, no PAT: the runner authenticates with its Actions registration
# alone; a resident gh token would be exactly the §3.6 deviation this box is
# meant to avoid.
! command -v gh >/dev/null 2>&1 \
    && ok "no gh CLI" \
    || fail "gh CLI on PATH — fulla holds no GitHub token by design"
[ ! -f "$HOME/.config/gh/hosts.yml" ] \
    && ok "no gh credentials file" \
    || fail "gh credentials file present: \$HOME/.config/gh/hosts.yml"

# No code-signing identity of any kind (§3.6 / §4.3: never import signing
# identities onto the test runner — the SEAT signs, from the bundled script).
# `security` can prompt under a GUI session and misbehave headless; watchdog
# it, and treat a hang as a failure to prove the posture.
if ident="$(with_timeout security find-identity -v -p codesigning 2>/dev/null)"; then
    # Anchored: "10 valid identities found" CONTAINS the substring
    # "0 valid identities found", so an unanchored match false-passes on
    # any multiple of ten — on exactly the posture this script proves.
    if printf '%s' "$ident" | grep -qE '^[[:space:]]*0 valid identities found$'; then
        ok "no codesigning identities"
    else
        fail "codesigning identities present: $(printf '%s' "$ident" | grep -cE '^[[:space:]]*[0-9]+\)') found — a test runner holds no signing identity (§3.6)"
    fi
else
    fail "security find-identity failed or hung after ${PROBE_TIMEOUT_SECS}s — cannot prove the no-identity posture"
fi

# --- Sudo posture -----------------------------------------------------------
# fulla has NO passwordless sudo; the guarded ci.yml never calls sudo on a
# self-hosted runner. `sudo -n true` SUCCEEDING is therefore the failure.
if with_timeout sudo -n true 2>/dev/null; then
    fail "passwordless sudo works — fulla's posture is no passwordless sudo at all"
else
    ok "no passwordless sudo"
fi

# --- avf mode ---------------------------------------------------------------
if [ "$MODE" = "avf" ]; then
    echo "== live AVF self-test (gate avf tier) =="
    # The avf-tier tests SELF-SKIP on a host that cannot run them, so the
    # tier exiting 0 proves nothing by itself. Assert the canonical
    # boot-exec-destroy e2e is listed PASS in the nextest output.
    avf_log="$(mktemp)"
    if (cd "$REPO_ROOT" && scripts/gate.sh avf) >"$avf_log" 2>&1; then
        if grep -E "PASS.*live_macos_happy_path_create_exec_destroy" "$avf_log" >/dev/null; then
            ok "live AVF e2e ran and passed under this session"
        else
            fail "gate avf tier exited 0 but live_macos_happy_path_create_exec_destroy did not PASS (self-skip?) — green-by-skip is not evidence; see the log below"
            cat "$avf_log" >&2
        fi
    else
        fail "gate avf tier FAILED under this session — distinguish the cause before deciding the label: (1) signing — are the test binaries codesigned with com.apple.security.virtualization? (2) entitlements — does codesign -d --entitlements - show it? (3) runner-session restrictions — does the same command pass in a plain SSH session for this user?"
        tail -80 "$avf_log" >&2
    fi
    rm -f "$avf_log"
fi

# --- Verdict ----------------------------------------------------------------
echo
if [ "${#FAILURES[@]}" -eq 0 ]; then
    echo "bootstrap-assert: ALL CHECKS PASSED ($MODE mode)"
else
    echo "bootstrap-assert: ${#FAILURES[@]} FAILURE(S) ($MODE mode):" >&2
    printf '  - %s\n' "${FAILURES[@]}" >&2
    exit 1
fi
