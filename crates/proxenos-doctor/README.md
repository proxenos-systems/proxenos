# proxenos-doctor

Standalone CLI for keyring diagnostics and test-cruft cleanup.

`proxenos-doctor` wraps `KeyringBackend` so you can verify
keychain availability and wipe `#[ignore]`-gated test entries
without standing up the full daemon. From milestone 3.8 onward the
daemon's startup `Broker::doctor()` runs the same probe code path
this CLI exposes.

## Subcommands

### `probe`

Runs a synthetic put/get/delete against the configured keyring
backend. Exits 0 on success, non-zero on any failure (with a
diagnostic message that distinguishes "keychain locked" /
"Secret Service down" / "platform error").

```bash
proxenos-doctor probe                          # default: service "proxenos"
proxenos-doctor probe --service proxenos-test  # probe the test namespace
```

The probe entry uses a fresh UUID-suffixed account so it can never
collide with a real credential, and the entry is deleted before
the command exits — no permanent state is left behind.

### `clean-test`

Wipes documented smoke-test accounts under service name
`"proxenos-test"`. Always succeeds (idempotent: missing entries
are silently skipped). Never touches `"proxenos"` entries.

```bash
proxenos-doctor clean-test
```

The "documented smoke-test accounts" are the four hard-coded
account suffixes the `proxenos-credentials` `keyring_smoke` test
suite touches. The list is duplicated in this binary so the cleanup
runs in lockstep with the tests; if the test suite grows new
accounts, both files update together.

## Service-name segregation

Production code uses service name `"proxenos"`. The
`#[ignore]`-gated test suite uses `"proxenos-test"`. The two
buckets never collide because the OS keychain APIs namespace
items by `(service, account)` — a `"proxenos"` and `"proxenos-test"`
entry with the same account UUID are different items. `clean-test`
operates only on `"proxenos-test"` so running it never removes
anything you didn't already plant via the test suite.

## Verification on macOS

Walk through the [Phase 3 verification sequence][verify] to
confirm the doctor + clean-test paths work end-to-end on your
machine. The whole sequence runs in under 10 seconds.

[verify]: ../../docs/foundation/phase-3-credential-broker.md
