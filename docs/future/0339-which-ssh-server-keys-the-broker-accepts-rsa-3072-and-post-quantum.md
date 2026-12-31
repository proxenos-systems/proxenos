# future/0339 — Which SSH server keys the broker accepts: RSA from 3072 bits, and post-quantum keys

> **Status:** Open
> **Kind:** hardening
> **Blocking:** None.
> **Trigger:** for part 2 (post-quantum keys): before a guest image or a built-in recipe carries OpenSSH 10.7 or newer,
> since logins to servers with such a key would then fail (read in the code, not run), or at the first login refused with
> `unsupported_hostkey_algorithm`. For part 1 (RSA from 3072 bits), apart from that: the decision to raise the minimum.
> **Related:** `future/0106` (the RSA range today), `future/0340` (a server key that an update adds),
> `crates/proxenos-ssh-agent-broker/README.md`

A sandbox signs in to an SSH server with a key that it never holds: the broker signs, if a grant names that server. The
broker knows the server by its host key, and learns that key in two ways.

## What both ways accept today

| | Session bind (`session-bind@openssh.com`) | Hostbound (`publickey-hostbound-v00@openssh.com`) |
|---|---|---|
| What it checks | the key, and the server's signature over the session | the key only: it is parsed and its fingerprint taken |
| RSA | 2048 to 4096 bits, counted in whole bytes | up to 16384 bits, the limit of `ssh-key` 0.7 |
| Ed25519, ECDSA P-256, P-384, P-521 | yes | yes |
| Host certificates | refused, `hostkey_certificate_unsupported` | refused, `malformed` with the detail `hostkey_certificate_unsupported` |
| Any other kind | refused, `unsupported_hostkey_algorithm` | refused, `malformed` with the detail `unsupported_hostkey_algorithm` |

A refused bind leaves the connection without a proved server, and the hostbound way can still prove it. A key refused in
the hostbound way refuses the signature itself, whatever the grant says.

## 1. RSA from 3072 bits, in both ways

**Proposed:** an RSA server key under 3072 bits is refused in the session bind and in the hostbound way. In one of them
alone it gains little, since the other would still prove the same server.

**Why 3072:** by NIST's estimate a 2048-bit RSA key has a strength of 112 bits and a 3072-bit key 128 bits, the same as
Ed25519 and P-256 (SP 800-57 Part 1 Revision 5, May 2020, table 2). NIST does not ask for this step. Its report on the
move to post-quantum cryptography (IR 8547, October 2026, section 4.1.1) treats all RSA signatures from 112 bits up
alike: deprecated after 2030, disallowed after 2035. It gives up the earlier plan to end 112-bit keys on 2031-01-01.
So a 3072-bit minimum is our own choice, and it is no protection against a quantum computer.

**Who would be refused:** a server whose connection uses an RSA key of 2048 bits, or of any size below 3072. OpenSSH's
`ssh-keygen` makes 3072 bits by default (read in 10.7), so these are mostly older servers and devices, and keys made
with an explicit size. A server that also has an Ed25519 or ECDSA key is normally not affected, because OpenSSH's client puts
those before RSA. It is affected if the client knows only the server's RSA key.

**This is a new refusal.** It goes to the operator by name when it is built, with its reason in the audit log and its
line in the user guide.

## 2. Post-quantum server keys

OpenSSH has two such kinds, each a pair of a post-quantum and a classical key: `ssh-mldsa44-ed25519`, enabled in 10.6
(2026-10-06), and `ssh-mldsa87-p384`, added in 10.7 (2026-12-28). Read in the source of 10.7:

- `ssh-keygen -A` makes both kinds of server key, and the server loads them by default.
- The client asks for them first. In 10.6 the first kind was last in the list.

**What happens today:** where client and server settle on such a key, the broker refuses it in both ways, and the login
fails, also with a grant that covers the server. The guest images for Linux and macOS hosts carry Debian
trixie's client, 10.0, which is older than both kinds, so it goes on using the server's other keys. A recipe that
installs a newer client, or a newer client in the guest images, brings the refusal. Read in the code, not run.

**What is missing:**

- **In `ssh-key`: nothing that we know of.** 0.7.1 reads and verifies both kinds, behind the features `mldsa44-ed25519`
  and `mldsa87-p384`. We build with neither. They bring in the crate `ml-dsa`, which is in the lock file already but not
  built: a new dependency, so it is asked for by name.
- **In the broker:** the two names, the check that a key is in its one valid form, the signature check for the pair, and
  the test vectors. For the Ed25519 half the question is whether the crate's check is as strict as our own.
- **To settle first:** the format is still an IETF draft (`draft-ietf-sshm-composite-sigs-01`, which both 10.7 and
  `ssh-key` 0.7.1 name). The plain `ssh-mldsa-*` kinds of another draft are not in OpenSSH 10.7's default list.
