<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# The Hermes demo's test sshd

The throwaway sshd that `../demo.sh` drives: Debian trixie-slim (by digest),
`openssh-server`, one user `demo`, key auth only, bound to the Mac's loopback.
The recorded run (`docs/prds/gortyn/results/hermes-demo.md`) used exactly these
two files. The host keys and `authorized_keys` it ran with were deleted at the
demo's close (2026-09-24), so a re-run starts from a fresh host key and needs
its own grant.

To rebuild, with `SSHD_DIR` (default `~/.proxenos/hermes-demo-sshd`) holding the
per-run files, never this directory:

```sh
docker build -t hermes-demo-sshd:s1 tools/hermes-demo/sshd
mkdir -p "$SSHD_DIR"
ssh-keygen -q -t ed25519 -N '' -C 'hermes-demo-sshd host key' \
  -f "$SSHD_DIR/ssh_host_ed25519_key"
ssh-add -L | grep '<your key comment>' > "$SSHD_DIR/authorized_keys"
docker run -d --name hermes-demo-sshd -p 127.0.0.1:2222:22 \
  -v "$SSHD_DIR/authorized_keys:/etc/ssh/keys/authorized_keys:ro" \
  -v "$SSHD_DIR/ssh_host_ed25519_key:/etc/ssh/keys/ssh_host_ed25519_key:ro" \
  hermes-demo-sshd:s1
ssh-keyscan -p 2222 127.0.0.1 | sed 's/^127.0.0.1/[localhost]:2222/' >> ~/.ssh/known_hosts
```

Then:

- On a seat armed `on`, a ceremony adds an `ssh-signing` userauth record for
  your key, user `demo`, and this host key's fingerprint
  (`ssh-keyscan -p 2222 -t ed25519 127.0.0.1 | ssh-keygen -lf -`). The demo's
  was `ssh-signing-mac-dev-hermes-demo-1` at grant seq 8.
- Update `GRANTED_FP` and `KEY_K` in `demo.sh` to the new fingerprints.

`usermod -p '*' demo` in the Dockerfile is load-bearing: `useradd` without a
password leaves the account locked, and sshd refuses a locked account even for
public-key auth.
