# future/0214 Acceptance 3 — the client matrix (measured 2026-11-04, rr-refusal-legibility S1)

Instrument: `stub_proxy.py` answers every CONNECT with one fixed refusal shape and
closes; it never dials. `run_matrix.sh` runs each client through it via
`HTTPS_PROXY`/`https_proxy` and records full output, exit code, and CONNECT count.
Raw outputs: `out-trixie/`, `out-mac/`, `out-mac-v5/`, `out-trixie/pip-retries1.txt`.

Shapes:
- v0 `403 Forbidden`, no body (today's bytes)
- v1 `403 destination_not_in_policy`, no body
- v2 `403 destination_not_in_policy` + text/plain body (Content-Length, Connection: close)
- v3 `403 Forbidden (proxenos: destination_not_in_policy)` + body
- v4 `502 dns_resolution_failed` + body
- v5 `403 Forbidden (proxenos: destination_not_in_policy; why: /run/proxenos/egress-refusal)`, no body

Hosts:
- **trixie** (the guest distro): `debian@sha256:a99cfc517144bc59b1978475ec53b46ecabec7e43635402ee5b77cc54cd1b20a`;
  curl 8.14.1 (OpenSSL), git 2.47.3, npm 9.2.0 / node 20.19.2, pip 25.1.1 / Python 3.13,
  cargo 1.85.1, go 1.24.4.
- **mac**: curl 8.7.1 (SecureTransport), git 2.54.0 (Apple), npm 11.20.0 / node 26.13.0,
  pip 21.2.4 / Python 3.9.6, cargo 1.98.0, go 1.27.3.

## Result (identical on both hosts except where noted)

| client (as run) | reason phrase shown? | body shown? | what it prints |
|---|---|---|---|
| `curl -sS` | **no** | no | `curl: (56) CONNECT tunnel failed, response 403` |
| `curl -sSv` | yes (in the `< HTTP/1.1 …` trace) | no | phrase in the verbose trace; final line as above |
| `git ls-remote https://…` | **no** | no | `fatal: unable to access '…': CONNECT tunnel failed, response 403` |
| `npm view` | yes | no | `npm error 403 403 <phrase> - GET https://…` + npm's own "forbidden by your security policy" hint |
| `pip download` | yes, **only in its retry WARNING** (default `--retries 5`; with `--retries 0` nothing) | no | `WARNING: Retrying … ProxyError('Cannot connect to proxy.', OSError('Tunnel connection failed: 403 <phrase>'))`, then `No matching distribution found` |
| `cargo generate-lockfile` | **no** | no | `[56] Failure when receiving data from the peer (CONNECT tunnel failed, response 403)` |
| `go mod download` | yes | no | `Get "https://…": <phrase>` (go prints the phrase, NOT the code) |

- **No client shows a body**, in any shape.
- The 502 (v4) behaves the same as the 403s, code aside.
- The pointer-carrying phrase (v5) passes through intact wherever a phrase is shown (npm, go,
  pip's WARNING, curl -v; mac + trixie pip).
- go prints the phrase INSTEAD of the status text: with the bare-reason phrase (v1) go prints
  only `destination_not_in_policy`, with no word naming who refused.
- Retries observed (CONNECT count per invocation): pip retries a 403 like any proxy error
  (2 with `--retries 1`; default 5 ⇒ 6); npm 11 (mac) sent 2 on the bodiless v0/v5 and 1 on
  v1–v3; every other client sent 1.

## Related measurement: OpenSSH prints the agent's key comment on a refused sign (Q5)

`.claude/ssh-measure/` — a local sshd + an ssh-agent holding one key added with `-c` and a
denying askpass (so the agent answers SSH_AGENT_FAILURE), the key's comment set to the
pointer text, NO `IdentityFile`, `IdentitiesOnly=no`:

```
sign_and_send_pubkey: signing failed for ED25519 "proxenos: some uses may need human approval; why: /run/proxenos/agent-refusal" from agent: agent refused operation
```

Identical for `ssh` and `git ls-remote ssh://…`, on OpenSSH_10.5p1 (mac) and
OpenSSH_10.0p2 Debian-7+deb13u4 (trixie). future/0214's *Unverified* comment-in-error path
holds on both.
