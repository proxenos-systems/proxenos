# What Proxenos protects, and what it does not

**Who it is for.** The first releases are for technically skilled people who run AI agents and local models on their own computers.

**There are known gaps.** [`security-posture.md`](security-posture.md) lists the open security items that we accept for now, and this page does not replace it. Items that at worst deny service or disclose an address are only in the public trackers.

## What we defend against today

This holds only if you share neither `~/.ssh` nor the state, runtime and program folders of `proxd`, our background service. `proxd` allows such a share and warns in its log. The warning can miss a folder that has a second path: for example, when `~/.ssh` is a link and you share the folder it leads to. Even a read-only share of `~/.ssh` lets the sandbox read the private keys there. `proxd` gives no warning for a read-only share of its program folder.

- **A misled or malicious agent, or hostile code in a repository or package.** In a sandbox, it can open the folders you share with it and its recipe's own storage. That storage, sign-ins included, stays for the next launch, also with another project. On macOS and Linux, it can open none of your other folders. On Windows, Windows itself serves the shared folders, with your own account's rights. The supplied recipes run in a virtual machine. (`architecture/sandboxing.md`)
- **A sandbox that reaches for the network.** `proxd` connects it only to the hosts and ports its recipe names, and cannot see what it sends. The supplied recipes name GitHub and the npm registry, also with a local model. (`architecture/network-policy.md`)
- **A sandbox that reaches for your keys.** For a model request through `proxd`, the model's key is added outside the sandbox. Other keys are inside only if you put them there, for example the API key that you give the interactive Claude Code recipe. If you let it use your SSH agent (macOS and Linux), it gets signatures, never the key. By default it can use every key in that agent, and `proxd` asks nobody; limits and approvals need a mesh and a setting. (`architecture/harness-recipes.md`)
- **A sandbox that reaches for `proxd`.** Its own channel to `proxd` cannot open a session with your rights.
- **A web page in your browser.** `proxd`'s control interface has no network port. The local model port refuses a request that has an `Origin` header, or whose `Host` is not this computer. (`decisions/0002`)
- **A stranger on the mesh or at a relay.** A machine accepts only keys on its member list, which your phone signed. A relay cannot read the traffic it passes on. It sees addresses, which machines talk, and when; some also see certificates or the member list. (`decisions/0012`)

## What we do not defend against yet

- **Other accounts on the same computer.** The first releases are for a computer that one person uses; a service with its own account counts as another. The local model port, which the packaged app opens by default, asks for a key that only your account can read. If you turn the key off, any account can use your models there, paid hosted ones that you allowed included. Other gaps stay open. (`user/local-endpoint.md`)
- **A mesh member that you do not trust.** Any member can read the others' audit logs, with the hosts they connected to.
- **A machine that was taken over, or whose keys were copied.** Mesh keys lie unencrypted on disk and in backups. Taking rights back is three things:
  - *Member list.* Each machine refuses the removed one only once it has the new list. Put it on one machine; the others take it from there when they can reach it. An unreadable list is skipped with only a warning in proxd's log, so check.
  - *Grants.* A separate file, spread the same way. A machine that is off, or runs an older version, keeps the old grants until it gets the new set. (`user/taking-access-back.md`)
  - *Relay.* It can let a removed machine back in, for example after a restart, and no warning comes. Machines with the new list still refuse it. On one of those, **Fleet** in the app can show whether the relay has the list too.
- **Our build and release chain, and flaws in software we build on.** Windows programs are not signed yet, we can learn of a flaw late, and an update server can hold a release back.

## Outside the design

Version 1 trusts your computer and phone: their systems, administrators, whoever holds them unlocked, and programs that run as you outside a sandbox. (`architecture/principles.md`, Principle 10) The root key has no copy: if you lose the phone, you set up the mesh again.

## Limits to know

- All code in a sandbox can use what you gave it: files, sign-ins, hosts, also those only its setup needed. A server it signs in to cannot tell it from you. Your own tools may follow links or run scripts in files it changed.
- A hosted model's company sees what you send. With fleet inference, so does the machine that answers.
- One approval covers one sign-in or signature, not what follows it. A standing grant asks nobody.
- The log can miss events without a visible gap.
- On Windows, a helper with full system rights runs the virtual machines.
- Someone on the same relay who knows your machine's mesh id can tell if it is online.

## Known faults that we track

Some happen in ordinary use, others after a fault or a stop. The log can name a wrong cause. Rights can outlive their session. A sandbox can run on past its time limit, or be reported as stopped when it was not. The phone's approval screen can leave out or misstate something.

## Report a problem

Privately, please: [`SECURITY.md`](../SECURITY.md).
