# The beta ring: operator runbook

This runbook stands up the BETA ring and takes it down again. It is for the
operator, who runs every step. Each step is written as `!` lines to copy, in
order, and each says how to undo it. Nothing here has been run yet. Every
mechanism below is a hypothesis until W2 executes it, and W2's transcript is
the record of what actually happened.

A ring is `{issuer keypair, entitlementd, relay set, app build}`
([`future/0057`](../future/0057-entitlement-deployment-rings.md)). The beta
ring's pieces:

| Piece | Where | Name |
|---|---|---|
| Issuer key | `/srv/proxenos-beta/issuer.key` on the entitlement host | new, beta only |
| entitlementd | `proxenos-entitlement-1`, compose project `entitlementd-beta` | `https://entitlement.beta.proxenos.systems` |
| Relay | agora-beta on its own public IP (Part B) | `fsn1.relay.beta.proxenos.systems` |
| App | Proxenos Root Beta, `systems.proxenos.ProxenosRoot.beta` | sandbox product `systems.proxenos.beta.relay.yearly` |

The release-readiness PRD's §Rings and its data inventory and custody tables
are the contract. This runbook must match them.

**Before you start (W1 outputs):**
- the beta App Store Connect key `entitlementd-beta`, downloaded once to
  `~/.proxenos/secrets/` (0600) on your Mac;
- its key id and the account's issuer id, kept in your notes only;
- the beta app record exists, so its sandbox notification URL can be set.

---

## Part A — entitlementd-beta (the entitlement host)

The host is `proxenos-entitlement-1` (`49.13.74.86`), where production
already runs. Production's files and project are not touched in Part A.

**The rule that keeps a beta command off production:** every compose command
names the project and the file, as an absolute path:

```
docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml …
```

The beta service is `entitlementd-beta`, and production's is `entitlementd`.
If you type a beta `comp add` against production's project, it fails with
"no such service" and production's database is not written.

### A1. DNS

`entitlement.beta.proxenos.systems` A `49.13.74.86`, DNS only (grey cloud),
the same as production's record. Check it from outside the homelab resolver:

```
! dig +short entitlement.beta.proxenos.systems @1.1.1.1
```

Expect `49.13.74.86`. **Undo:** delete the record.

### A2. Build the image on the host

Build it from a pushed, CI-green `release-readiness/beta` head, and record the
sha (`<sha>` below). The Dockerfile copies only the paths below, and `.dockerignore` allows
only these.

```
! git -C ~/workspace/proxenos archive --format=tar <sha> Cargo.toml Cargo.lock .dockerignore crates/proxenos-mesh-cert ee | ssh root@49.13.74.86 'mkdir -p /srv/build/proxenos-beta && tar -x -C /srv/build/proxenos-beta'
! ssh root@49.13.74.86 'cd /srv/build/proxenos-beta && DOCKER_BUILDKIT=1 docker build -f ee/crates/proxenos-entitlementd/Dockerfile -t proxenos-entitlementd:beta -t proxenos-entitlementd:beta-<sha> .'
```

BuildKit is required: stock Debian `docker build` refuses `RUN --mount`
(byzantion/10.6a, attempt 1). **Undo:** `docker image rm
proxenos-entitlementd:beta proxenos-entitlementd:beta-<sha>`. Production
runs a different tag, so its image is not affected.

### A3. The beta issuer key

```
! ssh root@49.13.74.86 'install -d -m 0750 -o 10001 -g 10001 /srv/proxenos-beta && docker run --rm -v /srv/proxenos-beta:/work proxenos-entitlementd:beta keygen --out /work/issuer.key --pub-out /work/issuer.pub && chown 10001:10001 /srv/proxenos-beta/issuer.key && chmod 0600 /srv/proxenos-beta/issuer.key && ls -ln /srv/proxenos-beta/'
```

`keygen` prints `issuer_pub_sec1` and `issuer_key_id`. Write the
`issuer_key_id` in your notes as the BETA issuer, beside production's
(`b5e587ff4a25ec65`). They must differ. The relay's startup log names the id
of every pin it loads, which is how you see which ring a relay belongs to.

The key is generated on the host and never leaves it, and it has no backup.
Losing it means minting a new one and re-pinning the beta relay. `keygen`
refuses to overwrite an existing file.

**Undo:** before any voucher is minted, delete
`/srv/proxenos-beta/issuer.{key,pub}`. After that, use Runbook 2's rotation
in the entitlementd README.

### A4. The beta ASC key

The download is named `AuthKey_<KEYID>.p8`. Copy it to the host as
`asc.p8`, so the key id is never in a filename on the host:

```
! scp ~/.proxenos/secrets/<the downloaded .p8> root@49.13.74.86:/srv/proxenos-beta/asc.p8
! ssh root@49.13.74.86 'chown 10001:10001 /srv/proxenos-beta/asc.p8 && chmod 0600 /srv/proxenos-beta/asc.p8 && ls -ln /srv/proxenos-beta/'
```

On your Mac, rename the download too (for example to
`~/.proxenos/secrets/asc-entitlementd-beta.p8`, mode 0600). The id lives in
your notes only. **Undo:** delete `/srv/proxenos-beta/asc.p8`. If the key
leaked, revoke it in App Store Connect.

### A5. The compose file

Copy `ee/crates/proxenos-entitlementd/compose.beta.yaml` from the recorded
sha. On the host, replace the two `<…>` ASC values with the real ones. The
committed file never holds them.

```
! git -C ~/workspace/proxenos show <sha>:ee/crates/proxenos-entitlementd/compose.beta.yaml | ssh root@49.13.74.86 'install -d -m 0700 /root/entitlementd-beta && cat > /root/entitlementd-beta/compose.beta.yaml && chmod 0600 /root/entitlementd-beta/compose.beta.yaml'
! ssh -t root@49.13.74.86 'editor /root/entitlementd-beta/compose.beta.yaml'
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml config --quiet && echo OK; grep -c "<the " /root/entitlementd-beta/compose.beta.yaml'
```

Expect `OK`, then `0`: no placeholder is left. The file is kept away from
`/srv/proxenos-beta/`, so the keys never sit beside a compose file.
**Undo:** delete `/root/entitlementd-beta/`.

### A6. Start it

```
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml up -d && sleep 5 && curl -fsS http://127.0.0.1:8651/healthz && echo && docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml logs --no-color | grep -E "serving|app store rail|asc_key_rejected|forwarded"'
```

Expect all of these:
- `/healthz` answers `ok`;
- `entitlementd serving listen=0.0.0.0:8650 issuer_pub=04…` shows the BETA
  public key from A3, and `trust_forwarded_for=true`;
- `app store rail enabled bundle_id=systems.proxenos.ProxenosRoot.beta
  products=[systems.proxenos.beta.relay.yearly] environment=Sandbox`;
- no `asc_key_rejected` line. The ASC probe runs in the background, so
  check again after a minute.

Then confirm production is unchanged:

```
! ssh root@49.13.74.86 'curl -fsS http://127.0.0.1:8650/healthz; echo; docker ps --format "{{.Names}} {{.Image}} {{.Ports}}"'
```

**Undo:** `docker compose -p entitlementd-beta -f
/root/entitlementd-beta/compose.beta.yaml down`. That keeps the volume;
add `-v` only at decommission (A10).

### A7. The Caddy vhost

Add this block to `/etc/caddy/Caddyfile`, below production's block. Leave
production's block byte-for-byte as it is.

```
entitlement.beta.proxenos.systems {
        reverse_proxy 127.0.0.1:8651 {
                header_up X-Forwarded-For {remote_host}
        }
}
```

```
! ssh root@49.13.74.86 'cp -a /etc/caddy/Caddyfile /root/Caddyfile.pre-beta'
! ssh -t root@49.13.74.86 'editor /etc/caddy/Caddyfile'
! ssh root@49.13.74.86 'caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile && systemctl reload caddy && sleep 10 && journalctl -u caddy -n 20 --no-pager | grep -E "certificate obtained|error"'
! curl -fsS https://entitlement.beta.proxenos.systems/healthz; echo; curl -fsS https://entitlement.proxenos.systems/healthz
```

Expect "certificate obtained successfully" for the beta name, then `ok`
twice: beta, then production. Use no `-k`, since this is the reachability
Apple and App Transport Security need. **Undo:** `install -m 0644
/root/Caddyfile.pre-beta /etc/caddy/Caddyfile && systemctl reload caddy`.

### A8. The sandbox notification URL (W2 step 2)

In App Store Connect, open the beta app ▸ App Information ▸ App Store Server
Notifications. In the **Sandbox** field only, enter
`https://entitlement.beta.proxenos.systems/v1/appstore/notifications`.
Then run the round trip. The CLI reads the ASC values, bundle id and
environment from the container's environment, so it needs no flags:

```
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd appstore test-notification'
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd appstore test-notification --token <token>'
```

Run the second line a few seconds after the first, with the token the first
one printed. Expect Apple to report a successful delivery. **Undo:** clear
the URL field.

### A9. Comp grants

A comp grant is how testers get access. Each one lasts **90 days or less**.
The `--until` date is a UTC calendar day. The hash is the SHA-256 of the
tester's 65-byte root public key (`shasum -a 256 root-pub.sec1`), which the
tester sends you. **Keep the tester ↔ hash map in your notes, never in the
repository.**

```
! date -u -v+90d +%F
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd comp add <hash> --until <YYYY-MM-DD, at most 90 days out>'
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd comp list'
```

**Undo:** `… exec entitlementd-beta proxenos-entitlementd comp remove
<hash>`. To renew, add a new grant after the old one lapses, or remove the
old one and add again. An active comp grant refuses a second `add`.

### A10. Decommission (when the beta ends)

Destroy the volume **within 30 days of the beta's end**. The issuer key goes
with it, and so does the tester map in your notes.

```
! ssh root@49.13.74.86 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml down -v && docker volume ls | grep -c entitlement-beta-data'
! ssh root@49.13.74.86 'shred -u /srv/proxenos-beta/issuer.key /srv/proxenos-beta/asc.p8 && rm /srv/proxenos-beta/issuer.pub /root/entitlementd-beta/compose.beta.yaml && rmdir /srv/proxenos-beta /root/entitlementd-beta'
```

Expect `0` from the first line. Then remove the Caddy block (A7's undo) and
the DNS record, and revoke the beta ASC key in App Store Connect. There is
no undo: the beta ring is gone, which is the point.
