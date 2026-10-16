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

proxd reads the directory only if it is a directory, not a link, owned by
the daemon's uid, and writable by no one else. It trusts a file in it only if
the file:

- is a regular file, not a link;
- is owned by the daemon's uid;
- has no group or other permission bits;
- parses strictly.

The helper checks the same things. Both `enroll` modes check the directory
first, before the Enclave or the token, and refuse in proxd's words:
`failed factors_dir_not_a_directory`, `factors_dir_wrong_owner`,
`factors_dir_writable_by_others` or `factors_dir_unreadable`. A missing
directory is created 0700. `sign` reads the file only if it passes the file
checks above, and otherwise answers `failed helper_unavailable` before
`ready`.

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

Readiness makes four checks, in order: the session (on the console and not
locked), `canEvaluatePolicy`, the enrolled finger set (the stored
domain-state hash), and the blob's load. `<kind>` comes from proxd's closed
`factor_failure` set:

| Kind | When |
|---|---|
| `session_locked` | the screen is locked, or the session is not on the console (another user is switched in), or there is no GUI session (before `ready`); or −25308 (after) |
| `biometry_unavailable` | LAError −4 (lid closed), −5, −6, −12, −13 |
| `biometry_not_enrolled` | LAError −7 |
| `biometry_locked_out` | LAError −8 |
| `key_invalidated` | the finger set changed: a hash mismatch (before), CryptoTokenKit −3 (after) |
| `not_matched` | LAError −1, the wrong-finger retry limit (after) |
| `helper_unavailable` | anything no row names |

`declined` is LAError −2 (Cancel or Escape). `signature_invalid` is proxd's
verdict alone; a helper that sends it is treated as malformed. Nothing is ever
written to stderr.

**The helper dies with proxd.** proxd passes its pid in
`PROXENOS_APPROVAL_PARENT_PID` and spawns the helper leading its own process
group, so launchd's kill of proxd's group does not reach it. If the helper's
parent is not that pid at startup, it exits 1 and writes nothing. If the
parent changes later (proxd died abruptly), the helper SIGKILLs its own group
within about 100 ms, taking the banner's `osascript` with it. A SIGKILL of the
helper dismissed the Touch ID sheet in 41 ms (gortyn/6.0, G4; that kill came
from the parent, and the self-sent one is assumed to act the same). The
YubiKey PIN dialog belongs to a system process (`coreautha`), and it was
measured still open after the helper's group was killed (2026-10-16,
mac-dev), so this watch does not close it. A hand run passes no pid and is
never watched.

## The YubiKey mode (gortyn/phase-7)

The same binary serves `yubikey_piv`: slot 9c of a YubiKey (ECCP256, PIN
ALWAYS, touch ALWAYS), through CryptoTokenKit. macOS draws its own PIN
dialog inside the signing call, so there is one helper and one sheet family
on a Mac (decision 3). `sign` takes the kind from the file's `format`; only
`enroll` takes `--kind`.

### Enroll

The key is generated outside Proxenos, once per token (`ykman piv keys
generate -a ECCP256 --pin-policy ALWAYS --touch-policy ALWAYS 9c`, then a
self-signed holder certificate so CryptoTokenKit shows the key). Then, at each
seat:

```sh
ykman --device <serial> piv keys attest -F der 9c leaf.der
ykman --device <serial> piv certificates export -F der f9 f9.der
proxenos-approval enroll --kind yubikey_piv <state_dir>/approval/factors \
    --serial <serial> --attestation leaf.der --attestation-issuer f9.der [--replace]
# proxenos-approval/1
# ok <state_dir>/approval/factors/yubikey_piv-<serial>-9c.json sha256:<factor fingerprint>
```

`ykman` writes PEM unless told `-F der`, on both lines. `enroll` refuses a
PEM leaf as `attestation_malformed`, and an issuer that is not ONE DER X.509
certificate as `attestation_issuer_malformed`.

`enroll` decodes the attestation LEAF through the linked Rust shim
(`macos/proxenos-factor-ffi`, the decode the daemon re-runs on every read;
Swift parses no X.509). It stores the f9 issuer as given once the shim finds it
one DER certificate; no field of it is read. Before writing, it refuses:

- a slot policy other than PIN ALWAYS + touch ALWAYS
  (`attestation_policy_not_pin_touch_always`);
- firmware older than 5.3 (`firmware_too_old`);
- a slot other than 9c (`wrong_slot`);
- a serial other than `--serial` (`serial_mismatch`);
- a leaf that does not decode (`attestation_malformed`, or
  `attestation_unreadable` when it cannot be read);
- the token itself, read raw beside CryptoTokenKit with the Linux helper's
  cross-check (`crates/proxenos-piv-card`, linked through the shim): no token
  with `--serial` (`token_absent`, also when the YubiKey attached has another
  serial: it is skipped once its serial is read; `token_busy` when a YubiKey
  is held by another program, `smartcard_unavailable` when the PC/SC service
  is out of reach), a slot 9c with no
  metadata (`slot_no_metadata`), a key that is not P-256 (`slot_not_p256`),
  imported (`slot_key_imported`) or not PIN ALWAYS + touch ALWAYS
  (`slot_policy_not_pin_touch_always`), or an attested key that is not slot
  9c's (`attested_key_not_slot_9c`);
- a PIN with no retries left (`pin_blocked`, before any PIN is typed);
- no token key equal to the attested key (`token_absent`).

Then one PIN + touch signature over a fresh challenge must verify against the
attested key (`signature_invalid` otherwise). The file is written 0600, never
over an existing one unless `--replace`. The attestation chain is not verified
(`docs/future/0242`).

### Sign

Readiness, before `ready`: the session, on the console and not locked (the
same check as Touch ID), the file, then the token read raw with the Linux
helper's own readiness reads (`crates/proxenos-piv-card`: PC/SC through
`PCSC.framework`, shared, no transaction, no entitlement), then a token key
equal to the enrolled one among CryptoTokenKit's (`token_absent` when none).
The raw read answers `smartcard_unavailable`, `token_absent` (no reader holds
the serial), `token_busy` (another program holds it), `key_invalidated` (slot
9c no longer holds the enrolled key, or the token reports it imported or off
PIN ALWAYS + touch ALWAYS) or `pin_blocked` (no retries left), all
before `ready`, nothing spent. Raw reads run before or after CryptoTokenKit's
call, never during it: a connect then blocks for the PIN dialog, and its first
command forces a second dialog (gortyn/7.0, G4). Then the request and sheet,
the banner, ONE `SecKeyCreateSignature` (the PIN dialog, then the touch), and
the DER signature as low-S r‖s through the shim. The key is found through an
`LAContext` whose `localizedReason` is the sheet, so the PIN dialog reads
"proxenos-approval is trying to <sheet>.", as the Touch ID sheet does: each
ask's dialog names its own request. `enroll`'s dialog carries no sheet.

| Outcome | When (gortyn/7.0 G9, measured) |
|---|---|
| `declined` | Cancel at the PIN dialog (LocalAuthentication −2) |
| `failed pin_blocked` / `failed pin_wrong` | CryptoTokenKit −5, "PIN verification failed, PIN blocked": the PIN's retries, read raw after the call returned, say which (none left: `pin_blocked`, which G9 d2 measured: Apple's dialog re-asks until the tries are spent; any left: `pin_wrong`; a token the read finds held or gone: `token_busy` / `token_absent`; any other unreadable count keeps CryptoTokenKit's own words, `pin_blocked`) |
| a "no touch" banner, then no answer; proxd's deadline ends the ask | the touch window ended inside the call (CryptoTokenKit −3 whose text carries the status word 6982, at least 12 s after the call began — below every measured touch window, 14.35–14.49 s on two keys, so a real expiry on those keys is never misread; an unmeasured key with a window under 12 s would answer `helper_unavailable`; any other −3 is `helper_unavailable`) |
| `failed session_locked` | the screen is locked or the session is not on the console (before), or −25308 (after) |
| `failed helper_unavailable` | anything no row names |

**One dialog per ask.** CryptoTokenKit asks the PIN per signature, so a
second call would be a second dialog. The helper makes one call and never
retries. A wrong PIN is not an error: Apple's dialog shakes and asks again in
place, up to the token's remaining tries. One ask can therefore spend every
remaining try, and three wrong entries in one dialog block the PIN (recover
with the PUK outside Proxenos); the next ask then refuses `pin_blocked` before
`ready`. `pin_wrong` comes only from a −5 that left retries, a case no
measurement has shown.

**The banner.** A Notification Center banner titled "Proxenos" carries the
sheet line, with "Enter the PIN, then touch the YubiKey when it blinks." under
it, posted before the signing call. When the touch window ends with no touch,
a second banner says "No touch on the YubiKey: this request was not
approved." A bare binary cannot use
`UNUserNotificationCenter`, so `osascript` posts it, under Script Editor's
icon, with the line passed as an argument, never as script text. A banner
that fails to post is silent and never refuses the ask. Its child inherits the
helper's process group, and a banner that has not exited after one second is
killed and reaped before signing starts.
