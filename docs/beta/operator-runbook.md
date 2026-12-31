# The beta ring: operator runbook

This runbook stands up the BETA ring and takes it down again. It is for the
operator, who runs every step. Each step is written as `!` lines to copy, in
order, and each says how to undo it. W2 (2026-11-10 and 11) ran Parts A and
B as they stood then; "As run in W2" below says what differed. Both have
changed since: Part A was rewritten for its own host on 2026-12-26 and changed
last on 2026-12-31 (A7), Part B changed last on 2026-12-31 (B6); no whole run
of either in today's form is recorded. Part A's A10, Part C and Part E have not
been run, and no whole run of Part D is recorded.

A ring is `{issuer keypair, entitlementd, relay set, app build}`
([`future/0057`](../future/0057-entitlement-deployment-rings.md)). The beta
ring's pieces:

| Piece | Where | Name |
|---|---|---|
| Issuer key | `/srv/proxenos-beta/issuer.key` on the entitlement host | new, beta only |
| entitlementd | `proxenos-entitlement-beta-1`, a host of its own, compose project `entitlementd-beta` | `https://entitlement.beta.proxenos.systems` |
| Relay | agora-beta on its own public IP (Part B) | `usw1-1.relay.beta.proxenos.systems` (relay set entry `usw1-1`, region `us-west`) |
| App | LLM Root Beta, `systems.proxenos.Root.beta` | sandbox product `systems.proxenos.beta.relay.yearly` |

The release-readiness PRD's §Rings and its data inventory and custody tables
are the contract. This runbook must match them.

### As run in W2: two dedicated US hosts

W2 (2026-11-10 and 11) built the beta ring on two new Debian 13 hosts in
Hetzner's US West location, not on the existing entitlement host and not on
fsn1: `proxenos-entitlement-beta-1` for Part A and `proxenos-relay-beta-1`
for Part B (B0a). Part A is written for that host:
- **Which host.** Every login of Part A names the beta host
  (`<beta entitlement host>`), `proxenos-entitlement-beta-1`. Production's
  entitlement host is another machine, and no step of Part A touches it.
- **What a fresh host needs first:** Debian's own `docker.io`, `docker-cli`,
  `docker-compose`, `docker-buildx` and `caddy` packages, installed before
  A2.
- **Login:** password login is off from the first boot (a cloud-config
  `ssh_pwauth: false` at create), and an `sshd_config.d` drop-in keeps sshd
  key-only (`PasswordAuthentication no`, `KbdInteractiveAuthentication no`,
  `PermitRootLogin prohibit-password`), checked with `sshd -T`.
- **Memory for W2's on-host build:** the smallest host type needed a
  temporary swapfile for the build. It was removed, and read back as gone,
  before A3's `keygen`, so no swap holds the issuer key's pages.
- **The entitlement host's journal** is set like B5's (memory only, seven
  days), for the web proxy's error lines (Part D).

**Before you start (W1 outputs):**
- the beta App Store Connect key `entitlementd-beta`, downloaded once to
  `~/.proxenos/secrets/` (0600) on your Mac;
- its key id and the account's issuer id, kept in your notes only;
- the beta app record exists, so its sandbox notification URL can be set.

---

## Part A — entitlementd-beta (the entitlement host)

The host is `proxenos-entitlement-beta-1`, which runs the beta service and
nothing else.

**Before each command, check that it names the beta host.** Every compose
command also names the project and the file, as an absolute path:

```
docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml …
```

The beta service is `entitlementd-beta`, and production's is `entitlementd`.
A beta `comp add` typed on production's host by mistake names another
project, file and service than production's, so it does not write
production's database.

### A1. DNS

`entitlement.beta.proxenos.systems` A `<beta entitlement host address>`, DNS only (grey cloud),
as production's record is. Check it from outside the homelab resolver:

```
! dig +short entitlement.beta.proxenos.systems @1.1.1.1
```

Expect `<beta entitlement host address>`. **Undo:** delete the record.

### A2. Build the image, and send it to the host

Build it on your Mac, not on the host. A build needs far more memory than the
service, and swap added for it could take in the keys of a service that already
runs there. (W2 built it on the host.) Build from a pushed, CI-green commit on
`main`, and record its sha (`<sha>` below). Its Dockerfile must have no cache
mount for `ee/target`: older commits have one, and it can put another commit's
program in the image. The Dockerfile copies only the paths below, and
`.dockerignore` allows only these.

```
! mkdir ~/entitlementd-<sha> && git -C ~/workspace/proxenos archive --format=tar <sha> Cargo.toml Cargo.lock .dockerignore crates/proxenos-mesh-cert ee | tar -x -C ~/entitlementd-<sha>
! cd ~/entitlementd-<sha> && docker build --platform linux/amd64 --provenance=false -f ee/crates/proxenos-entitlementd/Dockerfile -t proxenos-entitlementd:beta-<sha> .
! docker save proxenos-entitlementd:beta-<sha> | gzip | ssh root@<beta entitlement host> 'gunzip | docker load'
! docker image inspect --format '{{.Architecture}} {{json .RootFS.Layers}}' proxenos-entitlementd:beta-<sha> | shasum -a 256
! ssh root@<beta entitlement host> "docker image inspect --format '{{.Architecture}} {{json .RootFS.Layers}}' proxenos-entitlementd:beta-<sha> | sha256sum"
```

The last two lines must print the same hash, and neither may print an error
(two missing images print the same hash too). The host then has the same files
as the image you built, the program among them. The check does not compare the
image's settings, such as its start command. `linux/amd64` is the hosts' kind
of processor (`uname -m` there prints `x86_64`).

Only when both are true, make it the beta's image:

```
! ssh root@<beta entitlement host> 'docker tag proxenos-entitlementd:beta-<sha> proxenos-entitlementd:beta'
```

**Undo:** on your Mac, delete `~/entitlementd-<sha>` and run
`docker image rm proxenos-entitlementd:beta-<sha>`. On a host with no earlier
beta image, do A6's undo first if the service has started, then
`docker image rm proxenos-entitlementd:beta proxenos-entitlementd:beta-<sha>`.
If the beta service already ran there from an earlier image, don't remove
`beta`: A6 and A6b's weekly recreate start from that tag. Point it back with
`docker tag proxenos-entitlementd:beta-<earlier sha> proxenos-entitlementd:beta`,
and run A6's `up -d` again if the new image had started. In that case it works
only if `ee/crates/proxenos-entitlementd/migrations` is the same at both shas:
an older program refuses a database that a newer one has migrated.

### A3. The beta issuer key

```
! ssh root@<beta entitlement host> 'install -d -m 0750 -o 10001 -g 10001 /srv/proxenos-beta && docker run --rm -v /srv/proxenos-beta:/work proxenos-entitlementd:beta keygen --out /work/issuer.key --pub-out /work/issuer.pub && chown 10001:10001 /srv/proxenos-beta/issuer.key && chmod 0600 /srv/proxenos-beta/issuer.key && ls -ln /srv/proxenos-beta/'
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
! scp ~/.proxenos/secrets/<the downloaded .p8> root@<beta entitlement host>:/srv/proxenos-beta/asc.p8
! ssh root@<beta entitlement host> 'chown 10001:10001 /srv/proxenos-beta/asc.p8 && chmod 0600 /srv/proxenos-beta/asc.p8 && ls -ln /srv/proxenos-beta/'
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
! git -C ~/workspace/proxenos show <sha>:ee/crates/proxenos-entitlementd/compose.beta.yaml | ssh root@<beta entitlement host> 'install -d -m 0700 /root/entitlementd-beta && cat > /root/entitlementd-beta/compose.beta.yaml && chmod 0600 /root/entitlementd-beta/compose.beta.yaml'
! ssh -t root@<beta entitlement host> 'editor /root/entitlementd-beta/compose.beta.yaml'
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml config --quiet && echo OK; grep -c "<the " /root/entitlementd-beta/compose.beta.yaml'
```

Expect `OK`, then `0`: no placeholder is left. The file is kept away from
`/srv/proxenos-beta/`, so the keys never sit beside a compose file.
**Undo:** delete `/root/entitlementd-beta/`.

### A6. Start it

```
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml up -d && sleep 5 && curl -fsS http://127.0.0.1:8651/healthz && echo && docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml logs --no-color | grep -E "serving|app store rail|asc_key_rejected|forwarded"'
```

Expect all of these:
- `/healthz` answers `ok`;
- `entitlementd serving listen=0.0.0.0:8650 issuer_pub=04…` shows the BETA
  public key from A3, and `trust_forwarded_for=true`;
- `app store rail enabled bundle_id=systems.proxenos.Root.beta
  products=[systems.proxenos.beta.relay.yearly] environment=Sandbox`;
- no `asc_key_rejected` line. The ASC probe runs in the background, so
  check again after a minute.

**Undo:** remove A6b's weekly recreate FIRST (if it exists), or its next
run starts the ring again, then take the project down:

```
! ssh root@<beta entitlement host> 'rm -f /etc/cron.d/entitlementd-beta-log; docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml down'
```

That keeps the volume; `-v` is only for decommission (A10).

### A6b. A time bound on the container log

The container log gets a line every time a mesh's machines fetch their
daily voucher (`voucher minted`, at `info`; it names no root,
`docs/future/0189`, resolved), plus subscribe binds and Apple's
notifications. The service never logs a client IP address. The size caps (10 MB × 3) are
far more than a handful of testers write, so size rotation alone keeps
these lines for the whole beta. Recreating the container deletes its log,
so a weekly recreate bounds it at about 7 days (the operator's ruling,
2026-10-11). Each recreate refuses vouchers for a few seconds; seats retry.

```
! ssh root@<beta entitlement host> 'printf "%s\n" "# entitlementd-beta: recreating the container deletes its log (retention <= 7 days)" "0 4 * * 1 root docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml up -d --force-recreate >/dev/null 2>&1 && logger -t entitlementd-beta-log \"weekly recreate ok\" || logger -p user.err -t entitlementd-beta-log \"weekly recreate FAILED: the log retention bound is not enforced\"" > /etc/cron.d/entitlementd-beta-log && chmod 0644 /etc/cron.d/entitlementd-beta-log && cat /etc/cron.d/entitlementd-beta-log'
```

Check once by hand that a recreate empties the log. Expect a new container
id, `/healthz` answering `ok`, and only the startup lines in the log:

```
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml ps -q; docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml up -d --force-recreate && sleep 5 && docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml ps -q && curl -fsS http://127.0.0.1:8651/healthz && echo && docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml logs --no-color | wc -l'
```

This recreate is the only thing enforcing the 7-day bound, so check it
after each Monday, and whenever you are on the host. The container must be
younger than 7 days, and the journal must show `ok`, never `FAILED`:

```
! ssh root@<beta entitlement host> 'c=$(docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml ps -q); if [ -z "$c" ]; then echo "entitlementd-beta container NOT RUNNING"; else docker inspect --format "created {{.Created}}" $c; fi; journalctl -t entitlementd-beta-log --since "-8 days" --no-pager'
```

If it failed, or the container is NOT RUNNING, run the recreate by hand
(the line above the check) and fix the cause before the next Monday. On a
host whose journal is memory only, the `weekly recreate ok` lines do not
survive a reboot: the container's `created` time is then the evidence that
lasts.

**Undo:** delete `/etc/cron.d/entitlementd-beta-log`.

### A7. The Caddy vhost

Replace the package's default `/etc/caddy/Caddyfile` with these three blocks.
It is the only site on this host.

```
{
        servers {
                protocols h1
                timeouts {
                        read_header 20s
                        read_body 90s
                        idle 60s
                }
        }
}

http://entitlement.beta.proxenos.systems {
        redir https://{host}{uri} permanent
}

entitlement.beta.proxenos.systems {
        reverse_proxy 127.0.0.1:8651 {
                header_up X-Forwarded-For {remote_host}
        }
}
```

The first and second block limit how long a caller's connection may wait;
`compose.yaml` says why.

```
! ssh root@<beta entitlement host> 'cp -a /etc/caddy/Caddyfile /root/Caddyfile.pre-beta'
! ssh -t root@<beta entitlement host> 'editor /etc/caddy/Caddyfile'
! ssh root@<beta entitlement host> 'caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile && systemctl reload caddy && sleep 10 && journalctl -u caddy -n 20 --no-pager | grep -E "certificate obtained|error"'
! curl -fsS https://entitlement.beta.proxenos.systems/healthz
```

Expect "certificate obtained successfully" for the beta name, then `ok`.
Use no `-k`, since this is the reachability
Apple and App Transport Security need. **Undo:** `install -m 0644
/root/Caddyfile.pre-beta /etc/caddy/Caddyfile && systemctl reload caddy`.

### A8. The sandbox notification URL (W2 step 2)

In App Store Connect, open the beta app ▸ App Information ▸ App Store Server
Notifications. In the **Sandbox** field only, enter
`https://entitlement.beta.proxenos.systems/v1/appstore/notifications`.
Then run the round trip. The CLI reads the ASC values, bundle id and
environment from the container's environment, so it needs no flags:

```
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd appstore test-notification'
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd appstore test-notification --token <token>'
```

Run the second line a few seconds after the first, with the token the first
one printed. Expect Apple to report a successful delivery. Apple can take a
while to see a newly saved URL: in W2 (measured once) it took between 11 and
21 minutes, and the round trip answered error `4040007` until then. **Undo:**
clear the URL field.

### A9. Comp grants

A comp grant is how testers get access. Each one lasts **90 days or less**.
The `--until` date is a UTC calendar day. The hash is the SHA-256 of the
tester's 65-byte root public key (`shasum -a 256 root-pub.sec1`), which the
tester sends you. **Keep the tester ↔ hash map in your notes, never in the
repository.**

```
! date -u -v+90d +%F
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd comp add <hash> --until <YYYY-MM-DD, at most 90 days out>'
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml exec entitlementd-beta proxenos-entitlementd comp list'
```

**Undo:** `… exec entitlementd-beta proxenos-entitlementd comp remove
<hash>`. To renew, add a new grant after the old one lapses, or remove the
old one and add again. An active comp grant refuses a second `add`.

### A10. Decommission (when the beta ends)

Destroy the volume **within 30 days of the beta's end**. The issuer key goes
with it, and so does the tester map in your notes.

```
! ssh root@<beta entitlement host> 'rm -f /etc/cron.d/entitlementd-beta-log && ls /etc/cron.d/'
! ssh root@<beta entitlement host> 'docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml down -v && docker volume ls | grep -c entitlement-beta-data'
! ssh root@<beta entitlement host> 'shred -u /srv/proxenos-beta/issuer.key /srv/proxenos-beta/asc.p8 && rm /srv/proxenos-beta/issuer.pub /root/entitlementd-beta/compose.beta.yaml && rmdir /srv/proxenos-beta /root/entitlementd-beta'
! ssh root@<beta entitlement host> 'docker image rm proxenos-entitlementd:beta $(docker image ls --format "{{.Repository}}:{{.Tag}}" proxenos-entitlementd | grep ":beta-"); rm -r /srv/build/proxenos-beta; docker image ls proxenos-entitlementd'
```

The weekly recreate goes first: left in place, its next run would start
the ring again, and Docker would create the missing key paths as empty
directories. Expect `0` from the second line, and no image from the last
line. A host set up by today's A2 has no
`/srv/build/proxenos-beta`: that part prints an error there, and nothing is
wrong.

Then stop Caddy and remove its stored certificate for the beta name. The
Debian package keeps its data under `/var/lib/caddy`:

```
! ssh root@<beta entitlement host> 'h=$(hostname); if [ "$h" != proxenos-entitlement-beta-1 ]; then echo "hostname is $h, not proxenos-entitlement-beta-1: caddy KEPT"; else systemctl disable --now caddy; find /var/lib/caddy -type d -path "*/certificates/*" -name entitlement.beta.proxenos.systems -print -prune -exec rm -r {} +; find /var/lib/caddy -name "*entitlement.beta.proxenos.systems*" | wc -l; fi'
```

Expect the removed directory's path, then `0`. "caddy KEPT" means that the
line ran on another host, or that the beta host has another name: look which
before you go on, since on production's host this would stop its web proxy.
Then delete the DNS record (A1), and only after that the host
`proxenos-entitlement-beta-1`, in the hosting console: nothing else runs on
it, and its address can go to another customer, so the name must not point
there any more.

Finally revoke the beta ASC key in App Store Connect. On your Mac, delete
each `~/entitlementd-<sha>` folder and its `proxenos-entitlementd:beta-<sha>`
image. There is no undo: the beta ring is gone, which is the point.

---

## Part B — agora-beta (the beta relay host)

agora-beta is the beta ring's relay and coordinator: the production agora
binary, with its own config (`docs/beta/agora-beta.toml`) and unit
(`docs/beta/proxenos-agora-beta.service`). It pins the BETA issuer only, so a
production voucher can't verify on it and a beta voucher can't verify on
fsn1.

**It needs its own public IP (Q1).** agora's only TLS mode is ACME
TLS-ALPN-01, which validates on `:443` of the address the domain resolves to,
and fsn1's `:443` is production's. The default is a small separate box (B0a);
the alternative is a second IP on fsn1 (B0b). W2 took the separate box.

### B0a. A separate box (the default)

A small Debian 13 box (W2: Hetzner `cpx11` in US West), named (and so with hostname)
`proxenos-relay-beta-1`: B5 checks that name before it deletes anything.
Its firewall admits tcp/22, tcp/443, the `http_bind` port and udp/7842 (QUIC
address discovery, with a per-source limit on new flows, whose numbers are not
in this repository), and no other UDP
port: the coordinator's stays closed (`crates/proxenos-agora/README.md`, the
paragraph on UDP port 7842 and "Keep the coordinator's port closed").
Create user `proxenos`, with no login shell:

```
! ssh root@<beta relay IP> 'useradd --system --create-home --shell /usr/sbin/nologin proxenos && install -d -m 0755 -o proxenos -g proxenos /home/proxenos/bin && install -d -m 0750 -o root -g proxenos /etc/proxenos-agora-beta'
```

**Undo:** delete the box.

### B0b. A second IP on fsn1 (the alternative)

**Not for the beta:** every beta relay runs in a US region, and no beta host
is built in fsn1 (PRD DIST-2; rr-w2-rehearsal-region-1).

Attach a second public IPv4 to fsn1 and configure it on the interface. Then
narrow PRODUCTION's binds to the primary address. That is a production edit
and restart, so stage its rollback first:

```
! ssh root@<fsn1> 'systemctl cat proxenos-agora | grep ExecStart'
```

The `--config` path that line names is production's agora config (read it
there; don't assume the file's name). Copy it to
`/root/agora-config.pre-beta-ip.toml` with `cp -a`, then in it change `https_bind` and `http_bind`
from `0.0.0.0:…` to `<primary IPv4>:…`, then `systemctl restart
proxenos-agora`. Expect the B4 boot line (`boot-seeded slot loaded (hosted)
members=… policy=Production`) and house seats rejoining within a minute.
agora-beta's config then binds `<second IPv4>:443` and `<second IPv4>:<http
port>`, and its unit runs beside production's. **Undo:** `install -o root
-m 0644 /root/agora-config.pre-beta-ip.toml <production's config path>
&& systemctl restart proxenos-agora`, then detach the IP.

The rest of Part B is the same for both options. On fsn1, user `proxenos`
and its `bin/` already exist; create only the config directory:

```
! ssh root@<fsn1> 'install -d -m 0750 -o root -g proxenos /etc/proxenos-agora-beta'
```

### B1. DNS

`usw1-1.relay.beta.proxenos.systems` A `<beta relay IP>`, DNS only. Its suffix
`relay.beta.proxenos.systems` is the beta seats' `managed_suffixes`, which
is disjoint from production's `relay.proxenos.systems`.

```
! dig +short usw1-1.relay.beta.proxenos.systems @1.1.1.1
```

**Undo:** delete the record.

### B2. The binary

Build `proxenos-agora` (release, x86_64 Linux) at the recorded beta sha on a
Linux build box, then install it:

```
! scp <path to the release proxenos-agora> root@<beta relay IP>:/root/proxenos-agora-beta-<sha>
! ssh root@<beta relay IP> 'install -o proxenos -g proxenos -m 0755 /root/proxenos-agora-beta-<sha> /home/proxenos/bin/proxenos-agora && /home/proxenos/bin/proxenos-agora --help | head -1'
```

On fsn1 (B0b), the binary is production's own; don't replace it. **Undo:**
delete the file.

**Before an update.** Read the relay's `[coordinator] relay_urls`. With more
than one entry, agora from this build on does not start: name the box's own
relay only.

### B3. The ceremony that names the relay (with R4's runbook)

This is the Q2 default. agora-beta boots from the test mesh's root (the
iPad), not a new one. The snapshot it boots from must do two things:

- **name this relay in its signed relay set.** `[mesh] relay_urls` on a
  seat is bootstrap-only: once a snapshot installs, the signed ceiling
  governs, so a seat reaches this relay only through a ceremony that names
  it;
- **enroll agora-beta as a member.** Seats refuse to dial a coordinator
  that is not in their membership.

The order matters. W2's re-root dress rehearsal replays W3's order, as
R4's runbook lays it out:

1. **Comp the iPad root first** on the beta entitlementd (A9, `--until` at
   most 90 days out). That way the relay admits the test mesh as soon as it
   starts.
2. **Compose** against the INSTALLED test-mesh snapshot, with every current
   member carried forward and agora-beta as a new member. Membership is
   revocation by omission: a member left off the request is removed from
   the mesh. So read the members from the installed snapshot rather than
   naming them by hand:

   ```
   ! install -d -m 0700 ~/rr-beta-artifacts && cd ~/workspace/proxenos/spikes/iroh-mesh && target/debug/examples/dump_members <installed test-mesh snapshot.bin> > ~/rr-beta-artifacts/installed.json && jq '{epoch, member_count, revoked_device_uuids}' ~/rr-beta-artifacts/installed.json
   ```

   If `revoked_device_uuids` is not empty, stop: those carried certs need
   the operator's decision before any compose. Otherwise compose with every
   member:

   ```
   ! cd ~/workspace/proxenos/spikes/iroh-mesh && target/debug/mesh-root compose-request --installed <installed test-mesh snapshot.bin> $(jq -r '.members[] | "--existing \(.device_uuid)"' ~/rr-beta-artifacts/installed.json) --new agora-beta --mint agora-beta --artifacts ~/rr-beta-artifacts --relay 'usw1-1=https://usw1-1.relay.beta.proxenos.systems|us-west' --grants-none --out ~/rr-beta-artifacts/request.json
   ! jq '{existing: (.existing | length), new: (.new | length)}' ~/rr-beta-artifacts/request.json; jq .member_count ~/rr-beta-artifacts/installed.json
   ```

   Before the iPad signs, `existing` must equal `member_count`, and `new`
   must be `1`.

   `--mint` states that agora-beta's keys are new (the composer refuses a
   `--new` without `--mint` or `--adopt`). This writes `agora-beta.secret`
   (the transport key, 0600), `agora-beta.capability.key` (0600; nothing on
   the relay reads it) and `agora-beta.endpoint-id` into
   `~/rr-beta-artifacts`. Record the endpoint
   id: it fills the seat snippet's `[[mesh.coordinators]] endpoint_id`.

   This step is for our own test mesh. For a tester's mesh, agora-beta gets no
   key of either kind here: see Part E.

   **With LLM Root Beta on the iPad, the app takes the place of steps 2 and 3.**
   From the build on that can add the managed relay, it refuses this request,
   because the request adds a member. Tap **Add the managed relay** on the iPad and
   sign: that adds the relay and agora-beta, which then holds no capability key.
   Verify that list as step 3 says. After that, **Add a machine** adds each further
   machine, and the count grows by one each time. The app has agora-beta's endpoint
   id built in and no key is made here: use this way only for a relay that already
   has the `transport.key` of that id, and leave out B4's first line. It does not
   work in a mesh whose list already names agora-beta with a capability key, as
   steps 2 and 3 make it: the phone says that the request repeats another member's
   endpoint_id, and signs nothing. Make a new root for such a mesh first.
3. **Sign on the iPad.** The review shows one "Add machine" row
   (agora-beta), the relay set changing from empty to `usw1-1`, and the grant
   plane untouched. The relay's row also says "If you only expected a
   renewal, check with the sender first.", and "Close without signing" is
   highlighted: both are expected here, since this request adds a relay.
   Verify the snapshot offline before installing it
   anywhere:

   ```
   ! cd ~/workspace/proxenos/spikes/iroh-mesh && target/debug/examples/verify_snapshot <new snapshot.bin> <test-mesh root-pub.sec1> && target/debug/examples/dump_members <new snapshot.bin> | jq .member_count
   ```

   The new count must be the installed `member_count` plus one, and
   `verify_snapshot` must print the same `member_count`: it leaves out a
   member that this policy does not accept, and still says
   `"verified": true`.

Leaving LAN-only changes the test mesh's topology (`tools/fleet/test-mesh.md`
§Topology). The seat-side config is `docs/beta/seat-config.toml`; W2 step 4
installs it, with agora-beta's endpoint id in place of the all-zero
placeholder. The seat parses the placeholder without complaint, but no
coordinator answers to it, so check every seat's config before it starts.
The seats are remote; one line each, with that seat's state directory:

```
! ssh frigg "grep -c 'endpoint_id = \"0000000000000000000000000000000000000000000000000000000000000000\"' <frigg state dir>/config.toml"
! ssh fulla "grep -c 'endpoint_id = \"0000000000000000000000000000000000000000000000000000000000000000\"' <fulla state dir>/config.toml"
! ~/workspace/proxenos/tools/fleet/win-pwsh --host saga -c '$p = "C:\Users\proxenos\proxenos-seat\state\config.toml"; if (Test-Path -LiteralPath $p -PathType Leaf) { (Select-String -SimpleMatch -LiteralPath $p -Pattern "0000000000000000000000000000000000000000000000000000000000000000").Count } else { "MISSING" }'
```

Expect `0` from each. On saga, `MISSING` means the path is wrong: fix it and
run the line again. On frigg and fulla, an error instead of a count means the
same.

**Undo:** don't install the snapshot. The seats keep the installed one. If
it is already installed, the next ceremony composes `--lan-only` again.

### B4. Place the files

```
! scp ~/rr-beta-artifacts/agora-beta.secret root@<beta relay IP>:/etc/proxenos-agora-beta/transport.key
! scp <test-mesh root-pub.sec1> root@<beta relay IP>:/etc/proxenos-agora-beta/root-pub.sec1
! scp <new snapshot.bin> root@<beta relay IP>:/etc/proxenos-agora-beta/snapshot.bin
! ssh root@<beta entitlement host> 'cat /srv/proxenos-beta/issuer.pub' | ssh root@<beta relay IP> 'cat > /etc/proxenos-agora-beta/issuer.pub'
! ssh root@<beta relay IP> 'cd /etc/proxenos-agora-beta && chown proxenos:proxenos transport.key && chmod 0600 transport.key && chmod 0644 root-pub.sec1 snapshot.bin issuer.pub && wc -c root-pub.sec1 issuer.pub && ls -l'
```

Expect `65` bytes for both public keys. The Mac's copies of agora-beta's two
private keys are deleted after B6 shows the relay running on the key. Copy
the config from the recorded sha and fill in the ACME contact:

```
! git -C ~/workspace/proxenos show <sha>:docs/beta/agora-beta.toml | ssh root@<beta relay IP> 'cat > /etc/proxenos-agora-beta/config.toml && chgrp proxenos /etc/proxenos-agora-beta/config.toml && chmod 0640 /etc/proxenos-agora-beta/config.toml'
! ssh -t root@<beta relay IP> 'editor /etc/proxenos-agora-beta/config.toml'
```

On B0b, set the two binds to the second IPv4 here. Before B6 starts
anything, check that no placeholder is left and, on B0b, that neither
agora binds the wildcard address:

```
! ssh root@<beta relay IP> 'grep -c "<the " /etc/proxenos-agora-beta/config.toml; grep -nE "_bind" /etc/proxenos-agora-beta/config.toml'
! ssh root@<fsn1> 'grep -nE "_bind" <production's config path> /etc/proxenos-agora-beta/config.toml | grep -c 0.0.0.0'
```

Expect `0` from the first count. On B0b, expect `0` from the second line:
production binds the primary IPv4 (B0b) and agora-beta the second one.
(On B0a, skip the second line; the box is agora-beta's alone.)

**Undo:** delete `/etc/proxenos-agora-beta/`.

**Keep `transport.key` if you rebuild the relay.** The coordinator's endpoint id
comes from this key. The member list of each tester's mesh names that id, and so
do the settings of each machine. With another key, no machine reaches the
coordinator until its mesh has a new member list and the machine has new
settings. LLM Root Beta has the id built in too: with another key, it also needs
a new build. So the new host gets the key of the old one. The two relays must
never run at the same time with it. Keep this order: stop and disable the relay
on the old host, copy the key, and start the relay on the new host. Only when B6
shows agora-beta's endpoint id as the new relay's `coordinator_id`, delete the
key on the old host and any copy made on the way. If the old host is lost, the
key is lost too, since B6 deletes the other copies. The relay then needs a new
key, LLM Root Beta a new build, each mesh a new member list, and each machine new
settings. This page has no commands for these steps yet.

### B5. Retention, before the first start

Set this before agora-beta starts for the first time, so no tester's
address is ever written to disk. The bound is the operator's ruling
(2026-10-11), not a measurement; it is not observable at stand-up, and W2
checks only the storage location.

**The journal: memory only, at most about 8 days.** At `info` agora's journal
holds the relay's own startup, snapshot and sweep lines and connection-failure
error lines from its network library, and no client IP, no seat's endpoint id
and no root hash: access events trace at `debug`, and the journal prints only
allow-listed fields (`docs/future/0188`, resolved; measured on the beta relay
2026-11-12). An error line's message text is not filtered and could carry a
client address or id, so the journal is kept in memory only.
`Storage=volatile` keeps the journal in `/run`, so it is gone at every reboot.
A relay can run for months between reboots, so a time limit bounds it too.
journald deletes only whole files, and by default starts a new one monthly;
`MaxFileSec=1day` starts one daily, so `MaxRetentionSec=7day` removes a line
within about 8 days.

```
[Journal]
Storage=volatile
MaxRetentionSec=7day
MaxFileSec=1day
```

```
! ssh -t root@<beta relay IP> 'install -d /etc/systemd/journald.conf.d && editor /etc/systemd/journald.conf.d/50-retention.conf'
! ssh root@<beta relay IP> 'h=$(hostname); if [ "$h" != proxenos-relay-beta-1 ]; then echo "hostname is $h, not proxenos-relay-beta-1: journal KEPT"; elif [ ! -e /var/log/journal ]; then echo "no /var/log/journal: nothing to remove"; elif rm -r /var/log/journal; then echo "removed /var/log/journal"; else echo "FAILED to remove /var/log/journal" >&2; exit 1; fi'
! ssh root@<beta relay IP> 'systemctl restart systemd-journald && journalctl --header | grep "File path" | grep -vc "/run/log/journal/"; systemctl is-active rsyslog syslog-ng'
```

The removal line acts only on the separate box, whose hostname B0a sets
to `proxenos-relay-beta-1`; on fsn1 it would delete production's journal.
It says which branch it took. On B0b, "journal KEPT" is expected. On the
separate box, "journal KEPT" means the hostname is wrong: set it with
`hostnamectl set-hostname proxenos-relay-beta-1` and rerun. "FAILED"
exits non-zero; don't start agora-beta until it is fixed.

Expect `0` (every journal file is under `/run`; on fsn1, where the old
persistent files stay, expect their count instead), then `inactive` (or
"could not be found") for both syslog daemons. A syslog daemon would copy
agora's lines to `/var/log` whatever the journal's storage; if one is
active, `systemctl disable --now` it. On a fresh box, the files under
`/var/log/journal` that the `rm -r` line removes predate agora: boot and ssh
lines only.

**On fsn1 (B0b), this file changes PRODUCTION's journal too.** It is then
production's retention decision as well as the beta's. If you don't set it
there, change the notice's "relay's system log" row to fsn1's actual
retention **before any tester sees the notice**.

**No events file.** `agora-beta.toml` leaves `events_jsonl` unset, so the
relay writes no events file and needs no rotation. Every relay access event
is traced at `debug` (`crates/proxenos-agora/src/events.rs`), below the
unit's `RUST_LOG=info`.

**Undo:** delete the drop-in and restart journald.

### B6. The unit, and start

First the box's clock. Agora judges certificates by it, and at its start waits
up to 5 minutes for a time service to have set it, serving nobody meanwhile:

```
! ssh root@<beta relay IP> 'timedatectl show -p NTPSynchronized; systemctl is-active systemd-timesyncd chrony; systemctl is-enabled systemd-time-wait-sync'
```

Expect `NTPSynchronized=yes`, one `active`, and `disabled` (or `not-found`).
With no time service, install one first: without it every start of the relay
takes the 5 minutes. If the last line is `enabled`, run `systemctl disable
systemd-time-wait-sync` on the box: that unit waits without a limit, so with a
dead time service agora would never start.

```
! git -C ~/workspace/proxenos show <sha>:docs/beta/proxenos-agora-beta.service | ssh root@<beta relay IP> 'cat > /etc/systemd/system/proxenos-agora-beta.service'
! ssh root@<fsn1> 'systemctl cat proxenos-agora' | diff - <(ssh root@<beta relay IP> 'systemctl cat proxenos-agora-beta')
! ssh root@<beta relay IP> 'systemctl daemon-reload && systemctl enable --now proxenos-agora-beta && sleep 15 && journalctl -u proxenos-agora-beta -n 40 --no-pager | grep -E "coordinator up|issuer pin loaded|boot-seeded slot|ZERO|certificate|error|WARN"'
```

The diff should show only names, paths, the restart delay, and what
production carries as drop-ins: the time-sync target and the memory limit.
Until production's unit has it too, it also shows `MALLOC_ARENA_MAX=1`, which
gives the program one pool for its memory.
Expect all of these:
- `agora coordinator up`, with agora-beta's endpoint id (B3) as its
  `coordinator_id`. No other line shows which key the relay runs on;
- `issuer pin loaded issuer_key_id=<the BETA id from A3>`, and exactly one
  such line;
- `boot-seeded slot loaded (hosted) members=<N> epoch=<the B3 epoch>
  policy=Production`, where N is the test mesh's seats plus agora-beta;
- no `ZERO authorized endpoints` warning;
- the ACME certificate for `usw1-1.relay.beta.proxenos.systems`.

Read the memory limit back:

```
! ssh root@<beta relay IP> 'systemctl show proxenos-agora-beta -p MemoryMax -p MemorySwapMax; free -b | head -2'
```

`MemoryMax` is a number of bytes, half of the box's total unless another
limit was set on that box, and `MemorySwapMax` is `0`. `infinity` means that
there is no limit: stop, and look at the unit. A relay that hits the limit
restarts, with what every restart brings: its connections drop, and until
the members hand their lists in again it knows only the one in its boot
file, which can be older (owed release-readiness/t13/48). Two parts of what
the relay holds are bounded by design: a key cache of fixed size, and what
the coordinator's endpoint keeps for past arrivals, which each replacement
frees for new ones; the size that the system shows for the process need not
fall when that happens, and can go on growing until a restart
(`crates/proxenos-agora/README.md`).

Look at the relay's memory after the first start with this unit, after the
first few replacements, and then about once a month:

```
! ssh root@<beta relay IP> 'systemctl show proxenos-agora-beta -p NRestarts -p MemoryCurrent -p MemoryMax; grep "^file " /sys/fs/cgroup/system.slice/proxenos-agora-beta.service/memory.stat'
```

`MemoryCurrent` is everything that counts toward the limit; `file` in it is
the system's cache, which goes when memory is short. Stop and look for the
cause if `NRestarts` has grown since the last look, or if `MemoryCurrent`
without `file` is more than half of `MemoryMax`. The journal goes back about
8 days and may still say why it restarted.

Then, from the Mac:

```
! curl -sI https://usw1-1.relay.beta.proxenos.systems/ | head -1
```

Once that `coordinator_id` is the right one, delete the Mac's copies of
agora-beta's two private keys, by exact name, with a listing before and
after. With another id, delete nothing:

```
! ls -l ~/rr-beta-artifacts/
! rm ~/rr-beta-artifacts/agora-beta.secret ~/rr-beta-artifacts/agora-beta.capability.key
! ls -l ~/rr-beta-artifacts/
```

This is a plain removal, not `shred`: on the Mac's copy-on-write disk an
overwrite lands in new blocks, so `shred` would not erase the old ones
either. Check first that the disk is encrypted (`fdesetup status` reads
`FileVault is On.`). The transport secret then has one home, the relay.

**Undo:** `systemctl disable --now proxenos-agora-beta`.

### B7. Swapping `root_pub` (the re-root rehearsal, LAST)

When the test mesh moves to a new root (W2 step 4, replaying W3), the relay
moves last:
1. comp the NEW root on the beta entitlementd (A9);
2. let every seat move over; agora gives the new root a slot from its
   voucher, so seats keep working while the configured root is still the
   old one;
3. finally, install the new `root-pub.sec1` and its snapshot together, and
   **restart**. SIGHUP re-reads the snapshot only, and a snapshot under a
   root the relay doesn't pin fails verification.

```
! ssh root@<beta relay IP> 'cd /etc/proxenos-agora-beta && cp -a root-pub.sec1 root-pub.sec1.pre-reroot && cp -a snapshot.bin snapshot.bin.pre-reroot'
! scp <new root-pub.sec1> root@<beta relay IP>:/etc/proxenos-agora-beta/root-pub.sec1.new
! scp <new-root snapshot.bin> root@<beta relay IP>:/etc/proxenos-agora-beta/snapshot.bin.new
! ssh root@<beta relay IP> 'cd /etc/proxenos-agora-beta && mv root-pub.sec1.new root-pub.sec1 && mv snapshot.bin.new snapshot.bin && systemctl restart proxenos-agora-beta && sleep 10 && journalctl -u proxenos-agora-beta -n 20 --no-pager | grep -E "boot-seeded|failed|error"'
```

**Undo:** restore both `.pre-reroot` files and restart.

---

## Part C — decommission the relay (when the beta ends)

```
! ssh root@<beta relay IP> 'systemctl disable --now proxenos-agora-beta && shred -u /etc/proxenos-agora-beta/transport.key && rm -r /etc/proxenos-agora-beta /var/lib/proxenos-agora-beta /etc/systemd/system/proxenos-agora-beta.service && systemctl daemon-reload && systemctl status proxenos-agora-beta --no-pager 2>&1 | head -2'
```

Expect "could not be found". agora-beta's own TLS material (its ACME
account and certificate, `cache_dir`) lived in
`/var/lib/proxenos-agora-beta/acme`, which the `rm -r` above removed.
Then the journald drop-in from B5:
- **B0a (the separate box):** nothing to do; it goes with the box.
- **B0b (fsn1):** `/etc/systemd/journald.conf.d/50-retention.conf` is
  production's journal setting by then. Keeping it or removing it is the
  operator's decision, made with Q1. Don't remove it while agora-beta's
  lines (tester IPs) are still in memory: without it the 7-day limit is
  gone, and a flush would write them to fsn1's persistent journal. Wait at
  least 8 days after the `disable --now` above, until `journalctl -u
  proxenos-agora-beta` prints nothing. Then: `rm
  /etc/systemd/journald.conf.d/50-retention.conf && systemctl restart
  systemd-journald`.

Then delete the DNS record and either the box (B0a) or the second IP (B0b,
after restoring production's binds). Comp grants and the entitlementd side
end with Part A's A10. Every beta mesh loses this relay; each mesh's next
ceremony names a relay set without it.

---

## Part D — before any tester sees the notice

`docs/beta/README.md` makes retention promises. They hold only if the
steps that enforce them are live. **Don't send the notice to a tester until
every check below passes.** If one fails and you can't fix it, edit the
notice's matching row first, so it says what is actually true. Some rows have
no check here; the table says so.

```
! ssh root@<beta relay IP> 'systemd-analyze cat-config systemd/journald.conf | grep -E "^(Storage|MaxRetentionSec|MaxFileSec)="; journalctl --header | grep "File path" | grep -vc "/run/log/journal/"; systemctl is-active rsyslog syslog-ng; grep -c "^events_jsonl" /etc/proxenos-agora-beta/config.toml'
! ssh root@<beta entitlement host> 'systemctl is-active cron; cat /etc/cron.d/entitlementd-beta-log; journalctl -t entitlementd-beta-log --since "-8 days" --no-pager; c=$(docker compose -p entitlementd-beta -f /root/entitlementd-beta/compose.beta.yaml ps -q); if [ -z "$c" ]; then echo "entitlementd-beta container NOT RUNNING"; else docker inspect --format "created {{.Created}}" $c; fi'
! ssh root@<beta entitlement host> 'systemd-analyze cat-config systemd/journald.conf | grep -E "^(Storage|MaxRetentionSec|MaxFileSec)="; journalctl --header | grep "File path" | grep -vc "/run/log/journal/"'
```

| The notice's row | The check |
|---|---|
| The relay's system log: memory only, about 8 days | `Storage=volatile`, `MaxRetentionSec=7day` and `MaxFileSec=1day` are printed; the file count outside `/run` is `0` (on fsn1, only files that predate agora-beta); both syslog daemons are inactive |
| (no relay event file) | the `events_jsonl` count is `0` |
| The relay's memory: memory only, while the relay runs | no check here: agora-beta keeps its meshes, connections and member lists in memory and writes none of them to a file |
| The web proxy's error log: memory only, about 8 days | on the entitlement host, the same three journald settings and a `0` count outside `/run` |
| The entitlement service's log: about 7 days | `cron` is `active`; the cron line is printed; no `FAILED` in its journal; after the first Monday, a `weekly recreate ok` line and a container `Created` under 7 days old |
| Your first member list and your root's public key: deleted at the end of the setup session | no check here: this row is kept by hand, in Part E step 7 of each tester's session |
| Your subscription or grant: until the beta ends, the database destroyed within 30 days after | no check here: A10, when the beta ends |
| Who you are ↔ your root's fingerprint: deleted within 30 days of the beta's end | no check here: your notes, with A10 when the beta ends |
| TestFlight: Apple's policy | no check here: Apple keeps it |

On B0b (fsn1), without the B5 drop-in the first row is false. Keeping the
drop-in on fsn1 is the operator's decision (Q1); without it, change the
notice's journal row to fsn1's retention before sending it.

## Part E — a tester's first mesh (the session with the tester)

A tester's mesh is new. The tester makes it on the phone, in LLM Root Beta: the
root, then the managed relay, then each machine. No request file is needed, and
LLM Root Beta refuses one that adds a machine or a coordinator.

In a tester's mesh agora-beta is a member with **no capability key**, from the
first member list on. No key is made for it anywhere: never give it `--mint`
or `--adopt`. B3's `--mint` is for our own test mesh only.

The first tester's session is the first time that a tester's list is made on a
real phone. If the phone or the relay refuses it, the session ends there: do
step 7, and remove the comp grant (A9) if it was added. If `proxd join` has
been run on a machine by then, undo the joins first (after step 6).

**Before the session.** The tester's proxd and desktop app come from a build
that holds coordinator roles part 1 whole (DIST-18) and whose `proxd join`
knows the managed beta relays (step 5 needs it), and every other line of the
list "Before outside distribution" in
`docs/prds/release-readiness/README.md` holds for what the tester gets,
except what only this session can show (owed t13/85, point 4). The phone app
must have "Add the managed relay". Do not restart agora-beta from an hour
before the session until its end, and hold no other session in that time:
step 6 could not tell whether the relay has taken the tester's list. Just
before the tester signs the first machine (step 4), look when agora-beta last
started, with step 6's `systemctl show`. If that is less than half an hour
ago, wait until it is more.
Build the two tools that step 3 runs:

```
! cd ~/workspace/proxenos/spikes/iroh-mesh && cargo build --examples
```

1. **The root.** The tester creates the root in LLM Root Beta. The phone writes
   the root's public key, `root-pub.sec1`, only when it signs, so the comp grant
   (A9) waits for step 3.
2. **The relay.** The tester taps **Add the managed relay**, reads the page,
   taps **Review and sign** and checks two rows before signing:
   - the relay's row reads `usw1-1 · Relay authorized` and
     `https://usw1-1.relay.beta.proxenos.systems  (us-west)`;
   - "Add the relay's coordinator" shows agora-beta's whole endpoint id, in
     groups of four, and "No capability key".

   If one of them is not so, the tester closes without signing: that build has
   other values than this runbook, and the session ends there.
3. **Your two checks and the grant, before any machine joins.** The tester sends
   you the two files the phone shares for this list, `root-pub.sec1` and
   `snapshot-1.bin`. A number above 1 means that the phone had already recorded
   an earlier list: stop. The files hold public values only.

   First the root. The tester taps "Show root key QR + fingerprint" on the
   phone and reads you the Fingerprint (four groups of four). It must equal
   the first 16 characters that this prints:

   ```
   ! shasum -a 256 <full path of root-pub.sec1>
   ```

   Then verify the list under that root, and read the coordinator's slot:

   ```
   ! cd ~/workspace/proxenos/spikes/iroh-mesh && target/debug/examples/verify_snapshot <full path of snapshot-1.bin> <full path of root-pub.sec1> && target/debug/examples/dump_members <full path of snapshot-1.bin> | jq '.members[] | select(.endpoint_id == "7b430383ad6895d193f66ac4db41475e51c36ddd946819f8a93cc1f44b34823b") | .capability_pubkey'
   ```

   Expect `"verified": true`, a `member_count` of 1, and as the last line `""`
   (an empty string). A "No such file" error is a wrong path: fix the command
   and run it again. Anything else, or no last line: stop. No grant is added,
   and the session ends there (step 7).

   If both checks pass, add the comp grant (A9, on the beta entitlement host)
   for that `root-pub.sec1`.

**Where `proxd` is.** On a Mac it is inside the app:
`/Applications/Proxenos.app/Contents/MacOS/proxd`. On Linux the app keeps a
copy at `~/.local/share/proxenos/bin/proxd` once "Start the daemon at login"
has been on in its Settings, and the copy stays when the switch is off. On
both, the tester turns that switch on once first (it also writes the first
`config.toml`), and types the full path wherever a step says `proxd`.
`proxd identity` and `proxd join` need the daemon stopped: turn the switch
off before step 4, and on again at the end of step 5.

4. **Add the first machine.** On the machine the tester runs `proxd identity`
   ([`adding-a-machine.md`](../user/adding-a-machine.md), step 1) and brings the
   line or the file to the phone. There the tester taps **Add a machine**, enters
   the eight words that the machine shows, and signs. This makes list 2.
5. **Join.** The phone gives one file for the machine. Its name starts with
   `mesh-join-2-`. On the machine the tester runs `proxd join` with that
   file and types the 16 characters that the phone shows. `proxd join` must say
   that this mesh's settings are in `join.toml`. If it prints lines for
   `config.toml` instead, stop: the settings did not fit. Then the tester turns
   the switch on again and enters the join code on the phone.
6. **Check that the relay has the list.** The tester opens the app's Fleet pane:
   under Coordinator, the row that begins with the first 8 characters of
   agora-beta's endpoint id must show Connected "yes". That says only that the
   machine has reached the coordinator, not that the relay has taken the member
   list. So look on the relay too:

   ```
   ! ssh root@<beta relay IP> 'systemctl show proxenos-agora-beta -p ActiveEnterTimestamp; journalctl -u proxenos-agora-beta --since "-60 min" --no-pager -o cat | grep snapshot_installed'
   ```

   The time that counts begins half an hour before the tester first turned the
   switch on with this list, and ends now. If that is longer than an hour, put
   a longer time in place of `-60 min`. For all of it, three things must hold:

   - the relay's last start (the first line printed) is before it;
   - exactly one line has `source=publish epoch=2` and `members=2`, and its time
     (UTC, at the start of the line) is after the tester first turned the switch
     on with this list;
   - you have held no other session in it.

   The line names no machine and no mesh, and another mesh that is still on
   its second list gives the same one when it hands that list in, also again
   after a relay restart. The three together make that unlikely; they do not
   rule it out. The relay writes the line once for a list: if the switch goes
   off and on again, or a machine joins again with the same list, no new line
   comes, and the first one counts.

   If one of the three does not hold after two minutes, do not take the list
   as handed in, whatever the pane shows. Then, or if the pane does not show
   "yes", the session ends there: undo the joins (below), then step 7, and
   remove the comp grant (A9).

   Then the tester repeats steps 4 and 5 for each further machine. Each one
   makes a new list, with a number one higher. The other machines get it through
   the coordinator.

**Undoing the joins.** If the session ends after `proxd join` has been run on
any machine, whatever the reason (a join that stopped part-way, a daemon that
does not start, a machine that does not reach the
coordinator, a relay that refuses), the tester does this on each machine on
which it was run, before step 7:

- turns the "Start the daemon at login" switch off, as before step 4;
- takes the whole `[mesh]` table out of `config.toml`, with everything under
  it: the `[mesh]` line, a relay choice made in the app's
  Fleet pane, and the `[mesh.entitlement]` and `[[mesh.coordinators]]`
  tables. A join with the join file adds nothing there, so mostly there is
  nothing to take out. This
  comes first because `proxd leave` reads `config.toml` and stops at a
  mistyped line;
- runs `proxd leave` with the full path, on a Mac
  `/Applications/Proxenos.app/Contents/MacOS/proxd leave`. It prints "Left
  the mesh. Removed:" and the files it removed: after a finished join the
  root key, the member list, its record of the join, and proxd's own copy
  of the list if the daemon had started. Where the join installed nothing,
  it says that this machine has no join record and removes nothing, which
  is right there. If it says that this state directory is in use, proxd has
  not stopped yet: wait until the switch shows off, and run it again. If it
  prints anything else, the tester stops there: the switch stays off, the
  tester sends you everything it printed and waits for your answer;
- turns the switch on again, once `proxd leave` has printed "Left the mesh"
  or has said that this machine has no join record. Before that the tester
  looks into `config.toml` once more: what is left of the `[mesh]` table
  comes out first.

What stays, besides what proxd has logged. On the machine: its own keys, its
identity file and, if proxd had fetched one, the relay pass
(`mesh/voucher.b64`); the pass opens nothing on the machine, and proxd
removes it when it next starts under another root. On the relay, if a machine
reached it: the root's public key and a hash of it, and the member list the
relay was handed, stay in memory until the relay restarts, or until seven
days after the mesh's last pass has run out (a pass runs at most seven
days); the hash and the number of the mesh's newest list stay at most until
the relay restarts. On the phone: the list it signed, and the way on from
that is not written yet.

7. **Clean up.** The tester deletes the copies of the join file (proxd
   installed its own). Delete your copies of `root-pub.sec1` and
   `snapshot-1.bin`. Keep no copy of what step 3 printed. Do this step also
   when the session ends early.
