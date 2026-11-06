# B20 F2 splice batch — predictions (written by the author BEFORE the verifier's runs)

Head under proof: 8de54fb8485b4908d0c9d697b82d066780aa71db (odin tree ~/fleet/proxenos-rr-main-findings,
staged from `git archive 8de54fb8`; `.staged-head` says 8de54fb8).
Pin filter (all three splices and the control):
`test(/(^|::)g1_container_clone_push_refusal_and_revocation$/)`
Env: `PROXENOS_REQUIRE_SSH_TOOLS=1 PROXENOS_REQUIRE_SECCOMP_PROBE=1`, after `. ~/.fleet-toolchain-env`.

| Splice | Patch (sha256, 16 hex) | Spliced file | Predicted verdict | Predicted failure (junit `failure message`) |
|---|---|---|---|---|
| S5 the proxy's admitted protocol re-pinned to Https | `S5-f2-g1-admitted-protocol-pinned-to-https.patch` (`d19cca73450d340e`) | crates/proxenos-sandbox/src/egress/proxy.rs | MET, 1 selected / 1 failed | the in-sandbox `git clone ssh://…` fails (exit 128) |
| S6 the `IdentityAgent` line dropped | `S6-f2-g1-identityagent-line-dropped.patch` (`5a6ac4676bf045e8`) | crates/proxenos-sandbox/src/ssh_plumbing.rs | MET, 1 / 1 | "ssh -G printed no identityagent" |
| S7 the presence check once per connection | `S7-f2-g1-presence-checked-once-per-connection.patch` (`51c92ad6ad3a103b`) | crates/proxenos-daemon/src/agent.rs | MET, 1 / 1 | "waiting for the agent socket to close" (the held connection outlives the revoke) |
| Control (no patch) | — | — | VIOLATED, 1 selected / 0 failed | — |

Original and spliced sha256 of each file at the head: `odin-hashes.txt` (same directory on odin).
