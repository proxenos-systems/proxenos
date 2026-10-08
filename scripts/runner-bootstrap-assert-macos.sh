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
# - Three modes:
#     default   — toolchain, platform, virtualization availability, disk,
#                 credential ABSENCE, sudo posture. Cheap; per-job.
#     --avf     — additionally prove live AVF works IN THIS SESSION by
#                 building the two scoped integration binaries against a
#                 prebuilt guest image, signing them, and running them
#                 directly. Both suite sentinels, zero skips, and the
#                 canonical in-guest exec evidence are required because the
#                 AVF tests self-skip on incapable hosts. Manual only until
#                 the runner carries the `avf` label; its verdict is the
#                 recorded input to claiming that label.
#     --ios     — additionally the iOS simulator lane's prerequisites: Xcode
#                 past its first launch, an iOS simulator SDK and runtime at
#                 the project's deployment target, and the two Rust iOS
#                 targets. Per-job, at the start of the `ios` lane: a box
#                 missing one must fail here, not green-by-skip later. The
#                 Xcode first launch needs sudo, so only the operator can fix
#                 that one (sudo xcodebuild -runFirstLaunch).
#
# Pins are the block below. Bumping one is a provisioning decision, not a
# drive-by edit: the pin exists so drift on the box is loud, not absorbed.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# --- Pins -------------------------------------------------------------------
EXPECTED_ARCH="arm64"
EXPECTED_MACOS_MAJOR="26"
EXPECTED_XCODE_MAJOR="27"      # --ios only; a box's Xcode upgrade bumps it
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
case "${1:-}" in
    --avf) MODE="avf" ;;
    --ios) MODE="ios" ;;
    "") ;;
    *) echo "usage: $0 [--avf|--ios]" >&2; exit 2 ;;
esac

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
# The self-hosted workflow never calls sudo. This probe proves the broad
# `sudo -n true` path is unavailable; it cannot prove that no command-specific
# NOPASSWD grant exists. Provisioning/operator inspection owns that stronger
# claim, so keep the message scoped to exactly what was tested.
if with_timeout sudo -n true 2>/dev/null; then
    fail "sudo -n true works — the runner has a broad passwordless elevation path"
else
    ok "sudo -n true refused"
fi

# --- avf mode ---------------------------------------------------------------
if [ "$MODE" = "avf" ]; then
    echo "== live AVF self-test =="
    # Not `gate.sh avf`: that tier assumes a DEV Mac. On a CI-only box two of
    # its assumptions fail before any VM boots (learned from the first fulla
    # dispatch, run 32463483698): build.rs wants a container engine to build
    # the guest image (fulla deliberately has none), and nothing in the tier
    # SIGNS the test binaries — unsigned ones parity-skip every live test.
    # So this mode requires a real prebuilt image (the CI guest-image-macos
    # artifact; runner-selftest.yml fetches it), builds --no-run, signs, and
    # runs the signed binaries DIRECTLY (cargo-run paths relink and strip
    # the signature). Skips are made fatal, and the canonical PASS lines are
    # asserted on top — green-by-skip is the failure mode this mode exists
    # to refuse.
    #
    # Scope: native_macos_vm (boot round-trip) + sandbox_live_e2e_macos
    # (daemon-level boot + exec-in-guest + policy paths). Narrower than
    # gate.sh avf's filter on purpose: the recipe live e2es need a local
    # inference backend a CI-only box does not run; the `avf` LABEL claims
    # "live AVF works under a runner session", which boot + exec proves.
    if [ ! -s "${PROXENOS_PREBUILT_MACOS_GUEST_IMAGE:-}" ]; then
        fail "avf mode needs PROXENOS_PREBUILT_MACOS_GUEST_IMAGE pointing at a real (non-empty) guest image — on a container-engine-free box, fetch the CI guest-image-macos artifact first"
    else
        avf_log="$(mktemp)"
        avf_ok=1
        for spec in "proxenos-sandbox native_macos_vm" "proxenos-daemon sandbox_live_e2e_macos"; do
            pkg="${spec%% *}"; filt="${spec##* }"
            bin="$( (cd "$REPO_ROOT" && cargo test --no-run -p "$pkg" --test integration 2>&1) \
                | sed -n 's/.*Executable tests\/integration\/main.rs (\(.*\))$/\1/p' | tail -1)"
            if [ ! -x "$REPO_ROOT/${bin#"$REPO_ROOT"/}" ] && [ ! -x "$bin" ]; then
                fail "avf: could not build/locate the $pkg integration test binary"
                avf_ok=0; continue
            fi
            case "$bin" in /*) : ;; *) bin="$REPO_ROOT/$bin" ;; esac
            (cd "$REPO_ROOT" && bash scripts/codesign-proxd-macos.sh "$bin") >>"$avf_log" 2>&1 \
                || { fail "avf: codesigning $pkg test binary failed"; avf_ok=0; continue; }
            # --nocapture is load-bearing for the skip guard below: libtest
            # captures a PASSING test's stderr and discards it, so without
            # it the "skipping ..." marker never reaches the log and the
            # guard is blind (PR #262 review, round 2). --test-threads=1 so
            # streamed lines can't interleave and break the ^-anchors.
            # PROXENOS_LIVE_INTERNET_TESTS: the scoped daemon suite carries
            # two real-internet egress tests (git clone allows/denies)
            # gated on this second opt-in — without it they self-skip and
            # the skip guard rightly refuses the verdict (round-4 dispatch
            # caught exactly that). A CI runner has real internet; the
            # verdict covers the egress path too.
            if (cd "$REPO_ROOT" && PROXENOS_LIVE_AVF_TESTS=1 PROXENOS_LIVE_INTERNET_TESTS=1 \
                    PROXENOS_REQUIRE_LIFECYCLE_PARITY=1 \
                    "$bin" "$filt" --nocapture --test-threads=1) >>"$avf_log" 2>&1; then
                echo "  ran: avf: $pkg $filt process exited 0; validating evidence"
            else
                fail "avf: $pkg $filt suite FAILED under this session — signing, entitlements, or runner-session restrictions; log tail below"
                tail -40 "$avf_log" >&2
                avf_ok=0
            fi
        done
        if [ "$avf_ok" = 1 ]; then
            # A daemon-suite self-skip prints "skipping <test>: ..." and
            # returns Ok(()) — libtest still lists the test "... ok", so an
            # ok-line grep alone cannot tell a pass from a skip (PR #262
            # review finding), and PROXENOS_REQUIRE_LIFECYCLE_PARITY arms
            # only the proxenos-sandbox suites. ANY TEST skip marker in the
            # scoped suites invalidates the verdict. UNANCHORED but scoped:
            # under --nocapture libtest prints "test <name> ... " with no
            # newline, so the FIRST streamed marker glues onto that line and
            # a ^-anchor misses it (observed live). The three spellings below
            # are the complete test-skip grammar in scope: named daemon skips,
            # the shared create_live marker used by six daemon tests, and the
            # sandbox parity marker. A bare "skipping" is deliberately NOT
            # enough: round 7 (run 32515051485) proved successful guest/kernel
            # logs contain "skipping root file system", "skipping orphan
            # cleanup", and "skipping backend probe".
            skip_re='skipping live_macos_|skipping \(SandboxCreate failed -- no image / backend unavailable\)|PARITY-SKIP'
            if grep -qE "$skip_re" "$avf_log"; then
                fail "avf: a scoped test self-skipped — green-by-skip is not evidence: $(grep -E "$skip_re" "$avf_log" | head -3 | tr '\n' ';')"
            elif ! grep -qE "test .*native_macos_vm::vm_create_destroy_round_trip" "$avf_log"; then
                fail "avf: the native AVF create-handshake-destroy round-trip was never selected — the filter or the binary is wrong"
            elif ! grep -qE "test .*live_macos_happy_path_create_exec_destroy" "$avf_log"; then
                fail "avf: the canonical exec-in-guest e2e was never selected — the filter or the binary is wrong"
            elif ! grep -q "in-guest bun" "$avf_log"; then
                # Under --nocapture the 'ok' verdict lands on its own line,
                # so a name+ok same-line grep can no longer match a real
                # pass (round-5 dispatch). The streamed test output is now
                # IN the log though, so assert the exec evidence directly:
                # the canonical e2e prints 'in-guest bun <version>' only
                # after a real exec inside the booted guest. Selected ∧ no
                # skip marker ∧ suite exit 0 ∧ this line = a real pass.
                fail "avf: canonical e2e selected and nothing skipped, but the 'in-guest bun' exec evidence line is absent"
            else
                ok "avf: both suite sentinels selected, zero skips, and canonical in-guest exec evidence present"
            fi
        fi
        rm -f "$avf_log"
    fi
fi

# --- ios mode ---------------------------------------------------------------
if [ "$MODE" = "ios" ]; then
    echo "== iOS simulator prerequisites =="
    # The floor is the project's own deployment target, read where
    # ios/tools/simulator-tests.sh reads it, so there is no second pin to drift.
    ios_target="$(sed -n 's/^[[:space:]]*IPHONEOS_DEPLOYMENT_TARGET = \([0-9.]*\);$/\1/p' \
        "$REPO_ROOT/ios/ProxenosRoot/ProxenosRoot.xcodeproj/project.pbxproj" | sort -u)"
    if [ "$(printf '%s\n' "$ios_target" | grep -c .)" -ne 1 ]; then
        fail "ios: expected one IPHONEOS_DEPLOYMENT_TARGET in the project, found '$(printf '%s' "$ios_target" | tr '\n' ' ')'"
    else
        xv="$(with_timeout xcodebuild -version 2>/dev/null | head -1 || true)"
        case "$xv" in
            "Xcode $EXPECTED_XCODE_MAJOR".*|"Xcode $EXPECTED_XCODE_MAJOR") ok "ios: $xv" ;;
            "") fail "ios: xcodebuild -version failed or hung" ;;
            *) fail "ios: '$xv', pinned Xcode $EXPECTED_XCODE_MAJOR — if the box was upgraded on purpose, bump the pin in this script in the same change, and re-run sudo xcodebuild -runFirstLaunch" ;;
        esac
        # Exit 0 only once the first-launch packages are installed; without
        # them simctl answers "Authorization is required".
        if with_timeout xcodebuild -checkFirstLaunchStatus >/dev/null 2>&1; then
            ok "ios: Xcode first launch done"
        else
            fail "ios: Xcode has not finished its first launch — the operator runs: sudo xcodebuild -runFirstLaunch"
        fi
        ver_ge() { awk -v a="$1" -v b="$2" 'BEGIN { na = split(a, x, "."); nb = split(b, y, ".");
            for (i = 1; i <= (na > nb ? na : nb); i++) { if (x[i] + 0 > y[i] + 0) exit 0; if (x[i] + 0 < y[i] + 0) exit 1 } exit 0 }'; }
        sdk="$(with_timeout xcrun --sdk iphonesimulator --show-sdk-version 2>/dev/null || true)"
        if [ -n "$sdk" ] && ver_ge "$sdk" "$ios_target"; then
            ok "ios: iphonesimulator SDK $sdk (deployment target $ios_target)"
        else
            fail "ios: iphonesimulator SDK '${sdk:-none}' is below the deployment target $ios_target"
        fi
        if rts="$(with_timeout xcrun simctl list runtimes -j 2>/dev/null)" \
            && printf '%s' "$rts" | jq -e --arg v "$ios_target" \
                'any(.runtimes[]; .platform == "iOS" and .version == $v and .isAvailable)' >/dev/null; then
            ok "ios: iOS $ios_target simulator runtime available"
        else
            fail "ios: no available iOS $ios_target simulator runtime (xcrun simctl list runtimes) — install it through Xcode's Components settings"
        fi
    fi
    if installed="$(cd "$REPO_ROOT" && rustup target list --installed 2>/dev/null)"; then
        for t in aarch64-apple-ios aarch64-apple-ios-sim; do
            printf '%s\n' "$installed" | grep -qx "$t" \
                && ok "ios: rust target $t" \
                || fail "ios: rust target $t not installed for the pinned toolchain (rustup target add $t)"
        done
    else
        fail "ios: rustup target list failed"
    fi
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
