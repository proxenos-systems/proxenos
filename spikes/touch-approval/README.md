# touch-approval — the gortyn/6.0 spike

A measurement, not a design: **what macOS does** when a helper spawned by a
LaunchAgent-launched daemon asks for Touch ID over a Secure Enclave key, and
what the ssh clients around it do while they wait. It answers the spike gates
G1–G8 of
[gortyn/phase-6](../../docs/prds/gortyn/phase-6-touch-approval.md) (§6.0 —
the spike gates) and decides the go/no-go on decision 4's Swift helper. The
measured numbers land as dated amendments in that PRD, the record in
`docs/prds/gortyn/results/M6.0.jsonl`, and the raw runs in
`docs/prds/gortyn/results/transcripts/M6.0-*`.

Everything here is throwaway. On a go, 6.1 promotes the helper's shape (not
this file) into the shipped `proxenos-approval`.

## Quarantine

Swift and node scripts only — no `Cargo.toml`, so the Rust workspace, the
acceptance gate and `cargo deny` never see it. Every file carries the SPDX
header anyway (the CI licence job scans Swift under `ios/` only today;
6.1 widens it for the shipped helper). Nothing here touches the dogfood
daemon: the spike's LaunchAgent has its own label, and the ssh legs use their
own agent sockets.

## What's here

| Piece | Role |
|---|---|
| `helper.swift` → `proxenos-approval` | the helper under test: `enroll`, `sign` (the two-phase line protocol, `ready` before the request), `probe` (readiness only), `load` (the blob alone), `selftest-sign`; raw errors and timings as JSON on stderr |
| `parent.swift` → `approval-spike-parent` | proxd's stand-in: runs as the spike's LaunchAgent (`ProcessType=Background`), spawns the helper by absolute path with pipes, a deadline and signals, and verifies the signature (CryptoKit P-256, as proxd's `p256` will) |
| `windows.swift` → `approval-spike-windows` | the display/focus instrument: the on-screen window list and the frontmost app, one JSON line per change |
| `build.sh` | CLT `swiftc` with no Xcode project (G8), and the signing variants: ad-hoc, ad-hoc + hardened runtime, Developer ID + hardened runtime, and the same inside an `.app` wrapper |
| `agent.sh` | load/unload the spike's own LaunchAgent (`systems.proxenos.approval-spike`) |
| `drive.mjs` | submit one job to the parent's spool and print its timeline |
| `summarize.mjs` | G5: per-ask stage times and N / p50 / p95 / max (nearest-rank) |
| `hold-agent.mjs` | an ssh-agent: G6 holds each sign N s then refuses or forwards it; G7 lists a key under a rewritten comment and refuses |
| `pipe-relay.mjs` | an ssh `ProxyCommand` wrapper that timestamps every chunk each way and the server closing (ssh reads nothing from the server while it waits on its agent, and its "Permission denied" after the last refused key is printed client-side) |
| `g6.sh` | one G6 leg: GitHub (`ssh -T`, `git push --dry-run`), odin and fulla over the mesh, `ssh-keygen -Y sign` |
| `g7.sh` | one G7 leg inside a guest: the failure lines for `userauth` and `-Y sign`, both comment variants |

## Running it

```sh
S=<scratch dir>                       # keep socket paths short: macOS caps them at 104 bytes
APPROVAL_SIGN_ID="Developer ID Application: …" spikes/touch-approval/build.sh $S/b1 b1
spikes/touch-approval/agent.sh load $S/b1/approval-spike-parent $S/spool
launchctl kickstart gui/$(id -u)/systems.proxenos.approval-spike   # see Traps
$S/b1/devid-rt/proxenos-approval enroll $S/key.json
node spikes/touch-approval/drive.mjs --spool $S/spool --id g1-1 \
    --helper $S/b1/devid-rt/proxenos-approval --cmd sign --key $S/key.json \
    --reason 'sign in to github.com as "git" for sandbox "demo-agent" …' --out $S/tx
spikes/touch-approval/agent.sh unload
```

## Traps

- **The lid.** With the lid closed (clamshell, externals attached),
  `canEvaluatePolicy` answers LAError −4 (`systemCancel`) before any sheet.
- **Speculative spawn.** A freshly bootstrapped `ProcessType=Background`
  agent can sit in `pended nondemand spawn = speculative` without starting;
  `launchctl kickstart` starts it.
- **Socket paths.** A scratch path is easily over the 104-byte `sun_path`
  limit; `hold-agent` and `g6.sh` use relative socket names.
- **The upstream agent prompts too.** Bitwarden's agent asks for its own
  authorization per sign and refuses after 60 s unanswered, so G6 refuses
  held signs by default (no upstream contact) and forwards only with
  `FORWARD=1` and the operator at the Mac.
- **Never the live labels.** `systems.proxenos.daemon` (the app) and
  `systems.proxenos.dogfood` (selfhost) are the running daemon's.
