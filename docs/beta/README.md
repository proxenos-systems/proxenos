# The Proxenos beta: what testers should know

You're testing Proxenos before its public release. This page says what the
beta is, what it costs, what it records about you, and what to expect. Each
section is short; read them all before you start.

## It's a separate ring

The beta runs on its own servers, with its own keys: an entitlement service at
`entitlement.beta.proxenos.systems` and a relay at
`usw1-1.relay.beta.proxenos.systems`. Your beta mesh is not part of any
production mesh. A beta pass doesn't work on a production relay, and a
production pass doesn't work on a beta relay.

The phone app is **LLM Root Beta**, a separate app from the production LLM
Root. Its icon is purple (production's is blue), and it shows a beta banner
on every screen.

## It costs nothing

Purchases in the beta app go through Apple's sandbox, so no money changes
hands. You don't have to buy anything at all. Your access is a **free grant
of 90 days or less**, which the operator adds for your mesh's root and can
renew.

## It may ask your age

LLM Root is for adults. If Apple says that the law where you are requires an age
check, Apple asks you to share your age range before you create a root. If the
app then stays on "LLM Root is for adults", check that you are online, tap "Try
again" and share your age range. If it still stays closed, tell the operator.

## What the beta records

| What | What's in it | Where it's kept | For how long |
|---|---|---|---|
| Your subscription or grant | your root's fingerprint (a hash of its public key), the grant's end date, and for a sandbox purchase Apple's transaction id and its status | the beta entitlement service's database | until the beta ends; the database is destroyed within 30 days after that |
| The entitlement service's log | a note each time your machines fetch their daily pass, one each time the app ties a purchase to your root, and one each time Apple sends a notification about your purchase. None of them names your root, your machines or your purchase; never your IP address, and the web proxy keeps no access log | the service's container log | at most about 7 days: the log is deleted weekly |
| The web proxy's error log | your IP address, only if a request fails at the proxy (for example during the few seconds of the weekly restart) | the entitlement host's system journal, kept in memory only and never written to disk | at most about 8 days, or until the entitlement host restarts |
| Who you are ↔ your root's fingerprint | your name or email beside your fingerprint | the operator's private notes, never the repository | deleted within 30 days of the beta's end |
| Your first member list and your root's public key | the two files your phone shares when you sign: the list (for each machine its two ids, its public key, two fixed labels that are the same for every tester, and the date its certificate ends; and the relay) and your root's public key. Nothing secret is in them, and the names you typed on the phone are not in the list | the operator's computer, for the check before your machines join | deleted at the end of the setup session |
| The relay's memory | which meshes and machines are connected, your root's public key and its fingerprint, the IP address and port each machine connects from, and the newest member list that one of your machines has handed to it, with every machine in it, connected or not (what a list holds: the row above), and that list's number | memory only | while the relay runs |
| The relay's system log | the relay's own status messages, and notes of connections it failed to set up. Your machines' IP addresses, their mesh ids and your root's fingerprint are not written there, though an error message is not filtered and could include an IP address or a mesh id | the relay host's system journal, kept in memory only and never written to disk | at most about 8 days, or until the relay host restarts |
| TestFlight | your Apple identity as a tester, crash reports, and any feedback or screenshots you send | Apple; the crash reports and feedback Apple passes on to us are kept in App Store Connect | Apple's policy |

**TestFlight sends crash reports and feedback to Apple.** Apple passes them
on to us; we use them only to fix bugs; they are kept in App Store Connect.
The app adds no analytics of its own. **The desktop app reports nothing** to
anyone.

## The desktop app

- **It doesn't update itself for now.** Its updater looks for
  a published release, and there is none yet, so it finds nothing.
  When a new build is ready, the operator sends it to you and you install
  it by hand.
- **On Linux, the AppImage is not signed.** It comes from the operator
  directly. Don't run a beta AppImage you got from anywhere else.
- **There are no Windows testers in this beta.**

## Joining, and keeping your mesh alive

- **The operator sets up your mesh with you.** The desktop app can't do it
  yet: its ceremony composer only handles changes that touch no grants, and
  the tool that composes a new mesh doesn't ship in any download. So
  onboarding is a session with the operator.
- **Check four things on the phone before you sign your mesh's first member
  list.** The "Add machine" rows are your machines plus one. Each of your
  machines' rows shows the first 16 characters of the endpoint id and of the
  capability key that `proxd identity` printed on that machine. The
  remaining row is the beta relay's coordinator: it reads "No capability
  key" and shows `7b430383ad6895d1`. Its whole endpoint id is
  `7b430383ad6895d193f66ac4db41475e51c36ddd946819f8a93cc1f44b34823b`. The
  relay's row reads `usw1-1 · Relay authorized` and
  `https://usw1-1.relay.beta.proxenos.systems  (us-west)`. If one of these
  is not so, close without signing and tell the operator.
- **What the coordinator does.** Your phone signs the list of machines in your
  mesh, but it isn't always on, and it sends the list nowhere itself. Once a
  new list is on one of your machines, the coordinator gets it from there,
  holds it and hands it to the others, and it helps them find each other.
  When you remove a machine, that is how the others find out. It can't change
  the list: only your phone can sign it, and every machine checks the
  signature.
- **Your machines' certificates last 90 days.** Before they lapse, you sign a
  renewal ceremony on your phone. If they lapse, your machines stop reaching
  each other until you do.
- **A machine can stay off the mesh after its network comes back.** If one
  does, restart the Proxenos daemon on that machine; that brings it back.
- **Losing your phone means re-pairing.** The root key lives in the phone's
  Secure Enclave and can't be backed up or restored. A new phone means a new
  root and setting up each machine again.

## The beta can be reset

The operator may wipe and rebuild the beta servers. Your mesh would then need
a new grant, and maybe a new ceremony.

---

**For the operator:** don't send this page to a tester until
[`operator-runbook.md`](operator-runbook.md) Part D passes. Its checks cover
the retention rows above that a command on the live hosts can show; the
runbook names the others. If one fails, edit the row first. This directory
also holds the ring's kit.
[`operator-runbook.md`](operator-runbook.md) is the ordered stand-up and
decommission. [`agora-beta.toml`](agora-beta.toml) and
[`proxenos-agora-beta.service`](proxenos-agora-beta.service) are the relay's
config and unit. [`seat-config.toml`](seat-config.toml) is a beta seat's
config additions. The entitlement side is
[`compose.beta.yaml`](../../ee/crates/proxenos-entitlementd/compose.beta.yaml).
