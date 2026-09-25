# The Hermes demo — the seq-8 ceremony and the recorded run (2026-09-24)

> An unnumbered demo (no phase, no version bump): Hermes Agent in a mac-dev
> AVF sandbox, launched from the registered `hermes` recipe, on odin's fleet
> model, behind an egress allow-list, with SSH through the brokered agent
> under a phone-signed, destination-bound grant. Raw transcripts:
> `transcripts/hermes-demo-*` — per beat a `.json` (the test-client records,
> base64 step streams), a `.txt` (the same, decoded) and an `-audit.jsonl`
> (every row of the beat's window that names its sandboxes, plus every
> `grant.*` row in the window); the ceremony under
> `transcripts/hermes-demo-ceremony-*`. Collected by
> [`tools/hermes-demo/demo.sh`](../../../../tools/hermes-demo/demo.sh), one
> subcommand per beat, each one `recipe launch --exec` so the transcript is
> exactly what ran.
>
> Box ↔ seat, stated once: thor is the seat `mac-dev` (AVF tier), running the
> attested selfhost bundle `proxd-6ee6d92` (`main` @ `6ee6d928`), armed
> `[grants] enforce = "on"` with the Bitwarden agent as the door's upstream.
> The recipe was registered from the branch `hermes-demo` @ `81fc5ef9` (CI run
> `36066532279`, green: 11 passed, the 5 `main`-only artifact producers
> skipped) as **`hermes` = `942e8ce2-b649-452f-831e-4f8300b72e13`**, content
> hash `3180118a…2692`; model `qwen3.8-27b-vllm`, which routes to odin's pool
> `154d48bc` (`hermes-demo-route-dryrun.json`, preset `prefer_local`). Hermes
> Agent v0.21.4 (tag `v2026.9.21`), warm in `~/.proxenos/hermes-s2/harness`.
> The test sshd is a Docker container on the Mac's `127.0.0.1:2222` with the
> stable host key `SHA256:SLePlX/KGZYmUPMOM1jFqfsWdp6aCgXkcbQ3ahsivyo` and key
> K (`SHA256:d0AFOTw1e9N93p99OATOS4Eq4rS262+Sj1ApvNjACBY`) in
> `authorized_keys`; the recipe declares `--ssh localhost:2222`.

## The ceremony — epoch 26 / grant seq 8

The grant plane runbook ([`phase-1-grant-ceremony-runbook.md`](../phase-1-grant-ceremony-runbook.md)),
end to end, on tools built from `956a7d40` (`hermes-demo-ceremony-tools.txt`).
The manifest (`-grants-seq8.json`, sha `8090477c…`) is the seq-7 manifest's
bytes verbatim through its last record, plus ONE appended record:
`ssh-signing-mac-dev-hermes-demo-1` — seat mac-dev, the seat itself as
requester, key K, `userauth`, user `demo`, destination `SLePlX…` (read live
from the running container with `ssh-keyscan`, `-keyscan-2222.txt`, and shown
beside the diff), `allow_unbound_destination false`, a whole 30-day window
(`1790283612 → 1792875612`). The composer carried all six seq-7 ids through
`mint_compare` and omitted none (`-compose-26.txt`, t0 `21:00:12Z`).

The phone rendered it (`-phone-approval-0{1,2}.png`): baseline epoch 25 / 8
members, "Membership and relay ceiling unchanged — a re-mint", grant set
7 → 8, no revoked section, one added card whose every row matched the
manifest — including `user: demo` and `destination: SHA256:SLePlX/…` — "6
grants unchanged", and the approve button "epoch 26 · grant set seq 8 — 1
added". Root fingerprint `9ed016bec53df028`, matched by the operator.

Offline, before any install (`-offline-verify.txt`): the snapshot verifies
under `production` at epoch 26 with the same 8 members; the grant set verifies
at seq 8, `scope_device_uuid null`, 7 records, `dropped_unverifiable 0`, the
eight per-member reads byte-identical, and the 7 decoded records equal the
manifest field by field. `issued_at` `21:03:51Z` (1790283831), so every cert's
`not_after` is **2026-10-24T21:03:51Z** — the phone's 30-day constant.

Install, per-seat files, no restarts (`-install-*.txt`, `-readback-*.txt`):
mac-dev (the compose host) took both files at `21:06:21.33Z`; its
`grant.set_installed{seq 8, records_verified 7, revoked []}` at **241035,
`21:06:23.786Z` is t_end — 6 min 11.8 s after t0**, most of it the approval.
The embedded coordinator carried epoch 26 to odin-dev, frigg and fulla within
1.2 s of mac-dev's install (`source coordinator`, `21:06:24.86–.91Z`), and
fsn1 logged `snapshot_installed source=publish epoch=26` at `21:06:24.63Z`,
so its boot-file refresh at `21:07:53Z` read "already current". Each Linux and
macOS seat then took seq 8 from its file (odin-dev 27234, frigg 4116, fulla
1568); the two stopped seats (mac, mjolnir) got both files for their next
start. `grant.set_rejected` stays at 0 everywhere. The daemons' own
`grant.set_aging` rows carry `cert_not_after_unix 1792875831`. The app's Grants
pane read seq 8 back with all seven bindings (`-grants-pane.png`). Phone
backup at 26/8, 14:25 PDT.

**Positive control** (§6.5, mac-dev the only armed seat;
`-positive-control.txt`): plain `ssh -p 2222 demo@localhost` from a `hermes`
sandbox (`0baeec70`) logged in as `demo@5ac1949ff6ef`; at 242645
`grant.allowed{ssh-signing-mac-dev-hermes-demo-1, advisory false, counted
false}`, adjacent to 242646 `agent.request{outcome served, message_type 13,
key_covered true, bound_by both, posture on, user demo, sign_kind userauth,
destination SLePlX…}`. This ran on the previous registration (`4c168097`,
the same grant surface; see H2 below for why it was re-registered).

**The certs-only ceremony is postponed a day, not discharged:** the lapse moves
2026-10-23 → 2026-10-24, so the next refresh is owed by **2026-10-17**.

## The demo — six beats

Every beat launched `hermes` fresh from the registered recipe, with setup
≈ 3–5 s warm, and destroyed it at the end. Hermes ran one-shot
(`hermes -z … --yolo`) against the brokered channel.

**1. Inference on the fleet, attributed** (`hermes-demo-inference.*`, sandbox
`18c3323a`, window 243961–244035). Hermes read two workspace files, wrote a
one-line summary and printed it, 23 s. Seven `route.decided` rows
(244005–244011) carry `actor_sandbox 18c3323a`; the `recipe.launched` row names
the recipe id and content hash. The guest's env is `HOME`, `TMPDIR`,
`HERMES_HOME`, `PATH`, the proxies, the OpenAI trio and `SSH_AUTH_SOCK`; the
one secret-shaped variable, `OPENAI_API_KEY`, is 22 characters — the public
constant `proxenos-keyless-local` (`launch.rs:35`); Hermes's own model block
has `api_key: ""`. `/proc/cmdline` is 1,233 bytes.

**No key material in the guest.** The agent socket lists only K's
fingerprint (it answers public keys; the private half stays in Bitwarden, and
at `on` only granted keys are listed). A sweep for PEM private-key headers
over `/harness /workspace /root /etc/ssh /run/proxenos` matched 18 files, and
every one is library source or cached documentation that contains the header
as a string (Hermes's own tests, `cryptography`'s SSH serializer, google-auth,
botocore's IAM examples, the uv cache's copies of the same). None is under
`/root`, `/etc/ssh`, `/run/proxenos` or `/workspace`, and none is a key.

**2. The web-search denial, told honestly** (`hermes-demo-egress.*`, sandbox
`7471c043`). Asked to search the web for the latest Hermes release, Hermes's
search and extract backends were refused at CONNECT — `mcp.exa.ai`,
`api.keenable.ai`, `duckduckgo.com`, each `403 destination_not_in_policy`
(`-egress-network.json`) — and it then answered anyway, **v0.21.5 /
`v2026.9.24`, published that day**, from `api.github.com`, which the recipe
allows because the install needs it. So the allow-list contains the agent; it
does not blind it: a host declared for the install stays reachable at run time
(there is no setup-only egress). Hermes described the policy refusal as "a
proxy error". The deterministic twin in the same sandbox: `curl
https://duckduckgo.com/` fails at CONNECT; `curl` of the GitHub releases API
returns `"tag_name": "v2026.9.24"`.

**3. SSH allowed, through Hermes's SSH backend** (`hermes-demo-ssh-allowed.*`,
sandbox `245dcb19`). With `terminal.backend ssh` → `localhost:2222` as `demo`,
Hermes ran `hostname; whoami; pwd` → `5ac1949ff6ef / demo / /home/demo`, then
`uptime; ls -la` on the remote, and plain `ssh` from the same sandbox printed
`REMOTE: demo@5ac1949ff6ef` through the injected ProxyCommand
(`proxenos-agent-entrypoint --egress-connect localhost 2222`), host key
`SLePlX…`, K offered and accepted. Five signatures in all
(243816/7 … 243879/80), each `grant.allowed{ssh-signing-mac-dev-hermes-demo-1}`
adjacent to a served `agent.request`: two per `hermes -z` run — the plain
ControlMaster and the SendEnv sibling Hermes keeps beside it — carrying that
run's home probe, directory setup, file sync and command, and one for the
plain `ssh`. Then the backend is reset to `local`.

**H2, refuted and fixed** (`hermes-demo-h2-*`). The first take, on the
registration before the fix (`4c168097`, sandbox `3b91f253`), failed exactly
here: 12 signatures were SERVED for two Hermes commands, and every connection
died after authenticating at `muxserver_listen: link mux listener … Bad file
descriptor`, Hermes retrying each time. OpenSSH creates a ControlMaster's
socket under a temporary name and `link()`s it into place; a probe
(`-h2-probe-link.json`) showed `link()` of a socket fails `EBADF` on both
virtio-fs mounts, `/tmp` is on the read-only root, and it works on the `/run`
and `/run/proxenos` tmpfs; a second probe (`-h2-probe-symlink.json`) showed a
virtio-fs symlink into `/run` passes. `81fc5ef9` makes `/harness/hermes-ssh` a
symlink to a fresh `/run/hermes-ssh` on every launch, pinned by
`hermes_ssh_control_dir_is_a_symlink_into_guest_tmpfs` (proved against three
spliced mutants). S1's H2 ("a socket binds on `/harness`, so ControlMaster
should work") tested bind and listen, not link.

**4. SSH refused — the impostor, in two layers.** A second container
`hermes-demo-impostor` — the same image and `authorized_keys`, its own host key
`SHA256:a2qhpdTYV3touOfFdIo3r9PKNcK1HUzMfGPj6C6hen4` — on the same
`127.0.0.1:2222`, the real one stopped for the beat.

- **A, the guest holds a pin** (`hermes-demo-impostor-pinned.*`, sandbox
  `154481d2`). The guest's `/run/proxenos/known_hosts` carries
  `[localhost]:2222 SLePlX…` (derived at create from the Mac's
  `known_hosts`). `accept-new` accepts only UNKNOWN hosts: plain ssh and
  Hermes both stop at `REMOTE HOST IDENTIFICATION HAS CHANGED … Host key
  verification failed`, before any authentication. The window holds three
  CONNECTs and **no `agent.*` or `grant.*` row** — no signature was ever asked
  for. Hermes refused to reset the pin on its own ("that changes security
  trust and needs your confirmation").
- **B, first contact** (`hermes-demo-impostor-first-contact.*`, sandbox
  `fe61958e`). The Mac's two `hermes-demo-sshd` known_hosts lines were removed
  for this one launch (restored after, byte-compared). Now `accept-new` does
  its job — `Permanently added '[localhost]:2222'` — K is offered and PK_OK'd,
  and the sign is refused: `agent refused operation`, `Permission denied
  (publickey)`, for plain ssh and for Hermes's backend alike. Three attempts,
  each the same four rows: the session-bind served with
  `destination_fingerprint a2qhpdTY…` (244351), the identities answer, then
  **`grant.denied{ssh-signing, no_matching_grant, advisory false}` (244355)
  adjacent to `agent.request{outcome refused, reason no_matching_grant,
  key_covered true, bound_by both, user demo}` (244356)**, and again at
  244373/4 and 244386/7. K was in the agent throughout (checked before and
  after), so this is the grant plane, not a locked vault. The grant binds
  `SLePlX…`, and the impostor presented `a2qhpdTY…`: the destination is the
  only conjunct that fails.

  The `grant.denied` rows carry no `actor_sandbox`; they are joined to the
  sandbox through the adjacent `agent.request`, which names it.

So under Hermes's `accept-new`, host-key checking still holds for a pinned host,
and on a first contact the destination-bound grant is the backstop: the
impostor is let in the door and gets no signature.

**5. Memory survives a relaunch** (`hermes-demo-memory.*`). In sandbox
`57ba49b7` Hermes saved "the Proxenos S3 demo codeword is SEQ-EIGHT" (line 3 of
`/harness/.hermes/memories/MEMORY.md`, on the host disk); a fresh sandbox
`fc4a67bd` answered **SEQ-EIGHT** from memory alone, noting S2's `HERMES-S2`
entry as a different codeword.

## Findings

1. **H2: ControlMaster on virtio-fs** — refuted as stated, fixed in
   `81fc5ef9` (above). Until the fix, every Hermes SSH command cost a served
   signature and failed.
2. **Two sandboxes sharing one harness folder race on Hermes's config.** An
   operator's app session (recipe `8d68dcce`, the pre-`956a7d40` egress) was
   running on the same folder; the demo's `hermes config set/unset` burst made
   it report "Your settings file … has a formatting error … No such file or
   directory" and save a "corrupt" copy byte-identical to the good one taken
   the same second. Hermes's config write is not atomic across processes.
3. **A sandbox can outlive every handle to it.** A test-client whose tool call
   was cancelled left sandbox `a4ba40c3` ACTIVE; its lifecycle capability died
   with the session (`sandbox destroy` → `code=revoked`), so nothing can
   destroy it short of the 24 h `wall_time` or a daemon restart (the
   future/0073 class, seen live).
4. **The Grants pane** says "No enforcement point is wired in this build yet …
   nothing is refused on account of a grant today" directly under
   "Enforcement on — verdicts are honoured", on a seat that refuses; and it
   truncates grant ids to eight characters (`ssh-frig` ×2, `ssh-sign` ×2).
5. **Allowed hosts stay reachable at run time** (beat 2): no setup-only egress.
6. **`grant.denied` has no `actor_sandbox`** (beat 4B): attribution by
   adjacency only.
7. **Hermes upstream moved during the demo** (v0.21.5 on 2026-09-24); the
   recipe's pinned tag (`v2026.9.21`) kept the install stable.
