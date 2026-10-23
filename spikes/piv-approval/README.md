# piv-approval — the gortyn/7.0 spike

A measurement, not a design: can a **YubiKey PIV slot-9c key** (P-256, PIN
ALWAYS + touch ALWAYS) sign proxd's existing approval request with no wire
change, and what do the token, PC/SC, CryptoTokenKit and the Linux desktop
actually do around it. It answers the spike gates G1–G11 of
[gortyn/phase-7](../../docs/prds/gortyn/phase-7-yubikey-approval.md) (§7.0)
and decides GO / NO-GO on the vocabulary (GO = G1 and G5 pass). The record is
`docs/prds/gortyn/results/M7.0.jsonl`, the raw runs
`docs/prds/gortyn/results/transcripts/M7.0-g*-*.txt`, and every measured
number replaces its hypothesis in the PRD as a dated amendment.

Everything here is throwaway. On GO, 7.2a promotes the APDU module's SHAPE
(`src/piv.rs`) into `proxenos-factor`, and 7.2b the Mac mode's; not these
files.

## Quarantine

Its own Cargo workspace (an empty `[workspace]` table, the `ios/mesh-cert-ffi`
pattern): the main gate, root `cargo deny` and the `unsafe` allow-list never
see it, and CI only checks that its lock resolves (`scripts/check-lockfiles.sh`;
it links `proxenos-grants`, so the lock carries the root's url/IDNA stack; its
Dependabot entry is the security-PRs-off one). It links exactly one workspace
crate, `proxenos-grants`, so G1 feeds the REAL request bytes
(`ApprovalRequest::ssh_sign`) and the REAL verify (`FactorPublicKey::verify`).
New dependency, flagged for 7.2a: `pcsc` 2.9 / `pcsc-sys` 1.3 (MIT). The
Swift instrument loads PCSC.framework through `dlsym` (its C module is marked
incompatible with Swift). Nothing touches the dogfood daemon: the Mac
LaunchAgent label is `systems.proxenos.piv-spike`, never
`systems.proxenos.dogfood`.

## Serial pinning (the rule every piece follows)

- Every `piv-spike` subcommand and every script REFUSES to start without
  `--serial <n>` (or `PROXENOS_PIV_SERIAL` for the binaries). There is no
  default serial.
- A reader whose token is not the pinned serial gets SELECT PIV + GET SERIAL
  (how a serial is learned at all) and is then disconnected; it is never
  chosen, never VERIFYed, never written (operator ruling, 2026-10-13: this is
  "never selected").
- The ONLY token writes are `destructive.sh`'s, on **39070350** by a literal:
  any other `--serial` refuses before `ykman` runs.
- VERIFY and GENERAL AUTHENTICATE go to **39070350 only**, by a literal
  (`SIGNING_SERIAL` in `src/main.rs`, `signingSerial` in `mac/ctk.swift`):
  `g1`, `g2`, the helper's PIN path, `ctk sign` and `ctk coexist` refuse every
  other serial, and the one function that sends either APDU checks it again.
  The retry counter is read with GET METADATA 80, never an empty VERIFY.
- The operator's keyring key (31781758) is READ-ONLY here: `info`, ATTEST, the
  f9 export, `enroll-read`, and the helper's readiness (G6: which key answers
  `ready`). Its one `ykman piv keys generate` is the operator's own, outside
  the spike.
- `parent` stops at the first `failed pin_wrong` / `pin_blocked`: a later
  ask would VERIFY the same PIN and spend another retry. The PIN file must be
  6–8 ASCII digits.
- The dock nano and the backup key are never enrolled or VERIFYed; the nano's
  presence on odin is G6's foreign-token arm (read-only `ykman piv info`
  before/after).
- VERIFY's data never reaches a log (the APDU header and the length only). The
  fixture key's factory PIN comes from a 0600 file in the session's scratch
  directory, never git.

## What's here

| Piece | Role |
|---|---|
| `src/piv.rs` | the APDU module: PC/SC, serial-pinned reader choice, SELECT / GET VERSION / GET SERIAL / GET METADATA / VERIFY / GENERAL AUTHENTICATE / ATTEST / GET DATA f9, TLV parsing; every exchange logged with timings |
| `src/attest.rs` | G5's throwaway decode (x509-parser 0.18; decision 18's production crate uses x509-cert instead): subject CN, issuer, public key, the Yubico `.3.3` / `.3.7` / `.3.8` / `.3.9` extensions |
| `src/main.rs` → `piv-spike` | `info` (everything readable without a PIN, plus G5's agreement checks), `g1`, `g2 --arm reissue\|loop`, `g12 --arm select\|noselect` (gortyn/7.2b: a raw GENERAL AUTHENTICATE with NO VERIFY right after CryptoTokenKit's −3/6982; 39070350 only), `helper` (the Linux helper's shape, speaking `proxenos-approval/1`), `parent` (proxd's twin: spawns a helper, one deadline, file-name-order fallback across `--enrolled-dir`, verify, one JSON line per ask = the replay vectors), `enroll-read` (a format-2-SHAPED file, scratch only), `decode`, `request`, `verify` |
| `destructive.sh` | 39070350 only: `setup` / `regenerate` (generate 9c + its self-signed holder certificate), `import-arm` |
| `ykman-reads.sh` | read-only `ykman` readings of any key (info, `keys info 9c`, `keys attest`, `certificates export f9`) |
| `mac/ctk.swift` → `piv-spike-ctk` | the Mac mode's stack: `sign` (CryptoTokenKit, the OS PIN dialog, `proxenos-approval/1`), `coexist` (G4: raw PC/SC + `TKSmartCard` beside a held CTK key), `probe`, `banner` |
| `mac/g12.sh` | G12, one arm: CryptoTokenKit's sign with the touch withheld, then `piv-spike g12` at once, with a spoken "touch now" (the key blinks through both windows); run under `mac/agent.sh` |
| `mac/build.sh`, `mac/agent.sh` | build (ad-hoc, with and without `com.apple.security.smartcard`; the phase-6 window instrument reused); run ONE command as the spike's LaunchAgent |
| `linux/build.sh` | build on odin with no box change (`PCSC_LIB_NAME` links `libpcsclite.so.1` verbatim) |
| `linux/g3.sh` | G3: the same read from the SSH session, from `systemd-run --user`, and with scdaemon holding the card |
| `linux/g10-*.sh` | G10: one reading (`g10-snapshot.sh`), the decision-6 candidate check (`g10-check.sh`), the recorder for an enabled user unit (`g10-recorder.sh`), the prompt + banner arm (`g10-prompts.sh`) |

## Running it

```sh
S=<the session scratch dir>; K=39070350
cargo build --release --locked                     # mac-dev
B=target/release/piv-spike
umask 077; printf '123456\n' > $S/pin-$K           # the fixture's FACTORY PIN only
./destructive.sh --serial $K --pin-file $S/pin-$K --out-dir $S/k setup
$B info --serial $K --der-dir $S/k --log $S/g5-$K.jsonl
$B enroll-read --serial $K --out-dir $S/enrolled
$B g1 --serial $K --pin-file $S/pin-$K --log $S/g1.jsonl
$B parent --serial $K --enrolled $S/enrolled/yubikey_piv-$K-9c.json --n 50 --out $S/g7.jsonl \
    -- $PWD/$B helper --pin-file $S/pin-$K --log $S/g7-helper.jsonl
$B g2 --serial $K --pin-file $S/pin-$K --arm loop --deadline-s 30 --log $S/g2.jsonl
mac/build.sh $S/mac
mac/agent.sh run $S/g9-1 -- $PWD/$B parent --serial $K --enrolled $S/enrolled/yubikey_piv-$K-9c.json \
    --out $S/g9-1/asks.jsonl -- $S/mac/plain/piv-spike-ctk sign --log $S/g9-1/ctk.jsonl
```

The mac-dev `parent --n 50` run measures **macOS PC/SC** (CryptoTokenKit-backed,
no pcscd) — G8's signatures and the touch path. The shipped Mac helper signs
through CryptoTokenKit; since 7.2b it also reads readiness and enrollment
metadata through the shared PC/SC module in its Rust FFI, before or after a
signature, never during it. G7's **readiness** distribution for the Linux
helper is odin's:

```sh
# from proxd's environment (a user unit); no touch: stop after `ready`
systemd-run --user --wait --pipe --collect $B parent --serial 39070350 \
    --enrolled ~/piv-spike/enrolled/yubikey_piv-39070350-9c.json --n 20 --stop-after-ready \
    --out ~/piv-spike/g7-warm.jsonl -- $B helper --pin-file ~/piv-spike/pin
# cold: pcscd runs --auto-exit, so a pause past its idle exit makes every ask
# pay the socket activation (the pause is the measurement's, not a guess:
# the transcript shows pcscd's PID changing)
… --pause-ms 70000 --out ~/piv-spike/g7-cold.jsonl …
```

On odin, from a `git archive` of the pinned commit: `linux/build.sh`, then
`linux/g3.sh`, the G6 `parent --enrolled-dir` runs, the G7 readiness runs
above, and the G10 recorder unit (its text is in `linux/g10-recorder.sh`).
Every write on odin is the operator's.
