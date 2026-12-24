# future/0331 — On macOS and Linux the SSH bridge does not ask who holds the target seat's SSH port

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking the first Windows build (operator, 2026-12-23,
> rr-ssh-port-owner-1). On Windows a target seat connects an admitted SSH
> stream only to the `sshd` service
> ([future/0284](0284-the-ssh-bridge-splices-to-whatever-holds-the-target-seats-loopback-port.md)).
> On macOS and Linux it connects to whatever listens on
> `127.0.0.1:<target port>`. Another local account that holds the port there
> receives the stream, sees the client's banner and key exchange, and costs the
> dialer one use of a counted grant. The dialer's ssh client still checks the
> host key against its pins, and stops before it logs in. Accepted for now and
> named in `docs/security-posture.md` (rr-ssh-port-owner-4).
> **Trigger:** a macOS or Linux seat with `serve_ssh = true` that other local
> accounts use, or any seat of that kind with an `ssh_target_port` of 1024 or
> more.
> **Related:** future/0284 (the Windows check);
> [future/0147](0147-a-harnesss-own-ssh-options-override-the-injected-client-config.md)
> §"A loopback impostor on the target seat" (a harness that loosens its own
> host-key check).

## The gap

Who can hold the port when sshd does not:

- **A port of 1024 or more, on macOS and Linux:** any local account.
- **Port 22 on Linux:** root, or a program with `CAP_NET_BIND_SERVICE`, at the
  default `ip_unprivileged_port_start` of 1024. So there is no gap at the
  defaults.
- **Port 22 on macOS:** not measured. By Apple's published kernel source, an
  ordinary account may be able to hold it while Remote Login is off.

## Why the Windows check does not carry over

It asks the Windows service manager for the process of one named service, and
compares that with the owner of the socket. macOS and Linux have no single
answer of that kind: sshd can be a launchd or systemd unit, a socket unit, or
started by hand. A rule "root holds it" would refuse the seat's own end-to-end
test, which runs sshd as the test's user on a high port.

## What to find out first

- On macOS, with Remote Login off: can a second ordinary account hold port 22,
  and does a connection to the seat's port reach it?
- Which question each system can answer to an ordinary account: who owns a
  listener, and who owns the other end of a connection.

## Where it came from

The plan for future/0284. The operator made it an item of its own.
