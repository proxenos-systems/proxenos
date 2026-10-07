# proxenos-approval

The runtime-approval factor's helper for a Mac (gortyn/phase-6,
[PRD](../../docs/prds/gortyn/phase-6-touch-approval.md) P6-1, P6-6). It holds a
P-256 key in this Mac's Secure Enclave behind Touch ID with the enrolled
finger set (`.biometryCurrentSet`: an added finger never inherits the power,
and there is no passcode fallback). proxd spawns it once per ask. The operator
runs `enroll` once per Mac, and again after changing fingerprints.

It was promoted from the gortyn/6.0 spike (`spikes/touch-approval/`). Keychain
access needs an App ID and a provisioning profile, so it uses a CryptoKit blob
in a file instead. It needs no entitlement, and `unsafe` stays out of the
daemon.

## Build

```sh
scripts/build-approval-helper-macos.sh              # -> target/release/proxenos-approval (ad-hoc signed)
scripts/check-approval-helper-macos.sh <path>       # name, identifier, hardened runtime, no entitlements
```

The Command Line Tools' `swiftc` is enough; no Xcode project is needed. Two
rules hold in every channel (selfhost, the proxd bundle, the DMG):

- **The file is named exactly `proxenos-approval`.** macOS shows the helper's
  file name on the sheet ("proxenos-approval is trying to …").
- **It is signed `--identifier proxenos-approval`.** Readiness compares the
  biometric domain-state hash recorded at enroll with the one it reads now.
  gortyn/6.0 measured one hash across the ad-hoc and Developer ID signings
  of a bare `proxenos-approval`, and another for an `.app` signed with a
  different identifier.

Selfhost and the app keep separate state dirs, so each enrolls on its own. A
factor file copied between them is not usable either: the DMG's helper
(inside `Proxenos.app`), handed an enrollment made by the selfhost helper,
answered `failed key_invalidated` before any sheet (gortyn/6.1, `M6.1`; only
that direction was measured).

## Enroll

```sh
proxenos-approval enroll <state_dir>/approval/factors [--replace]
# proxenos-approval/1
# ok <state_dir>/approval/factors/macos_secure_enclave.json sha256:<factor fingerprint>
```

`enroll` refuses (`failed exists`) if the file is already there, unless
`--replace` is given; the replacement is written to a temp name and renamed.
It also refuses when no finger is enrolled (`failed biometry_not_enrolled`),
and when Touch ID is unavailable, for example with the lid closed
(`failed biometry_unavailable`).

proxd reads the directory and trusts a file only if it:

- is a regular file, not a link;
- is owned by the daemon's uid;
- has no group or other permission bits;
- parses strictly.

Its startup log names the factor's fingerprint. selfhost's `status` says
whether one is enrolled.

## The protocol (`sign`)

```text
helper → proxenos-approval/1
helper → ready | failed <kind>          readiness, before the request: nothing spent
proxd  → <request, lowercase hex>
proxd  → <sheet text, one UTF-8 line>
helper → ok <r‖s, 128 lowercase hex> | declined | failed <kind>
```

Readiness makes four checks, in order: the session's lock state,
`canEvaluatePolicy`, the enrolled finger set (the stored domain-state hash),
and the blob's load. `<kind>` comes from proxd's closed `factor_failure` set:

| Kind | When |
|---|---|
| `session_locked` | the screen is locked (before `ready`), or −25308 (after) |
| `biometry_unavailable` | LAError −4 (lid closed), −5, −6, −12, −13 |
| `biometry_not_enrolled` | LAError −7 |
| `biometry_locked_out` | LAError −8 |
| `key_invalidated` | the finger set changed: a hash mismatch (before), CryptoTokenKit −3 (after) |
| `not_matched` | LAError −1, the wrong-finger retry limit (after) |
| `helper_unavailable` | anything no row names |

`declined` is LAError −2 (Cancel or Escape). `signature_invalid` is proxd's
verdict alone; a helper that sends it is treated as malformed. Nothing is ever
written to stderr.
