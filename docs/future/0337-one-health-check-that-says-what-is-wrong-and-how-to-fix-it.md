# future/0337 — One health check that says what is wrong and how to fix it

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. An idea, not a plan. Trigger: testers other than the operator meet a Proxenos that does not
> start or cannot launch a sandbox, and cannot tell why.

## The gap

When Proxenos does not work on a machine, the reason exists, but in different places, and a user of the app may see none
of them:

- **The daemon does not start.** `proxd` tries the machine's password store at every start and stops if that fails. The
  reason is in its own log.
- **No sandbox can run.** On Linux `proxd` writes one line at its start that names each missing prerequisite. The app shows
  the reason in Setup while it is connected, and when a launch fails.
- **The app cannot reach the daemon.** Its Status screen shows the error of the last try, and nothing about the cause.

`proxenos-doctor` answers part of this. `probe` tries the password store. `virtualization` says whether the machine can run
a sandbox on Windows and Linux, and what to do if not; on macOS it has nothing to check. It is a command of its own, built
from source only: no bundle contains it.

## What it would be

One check that goes through what Proxenos needs on this machine and says, for each point, whether it is right, what is
wrong and how to fix it. It is there in the app and as a command, and both give the same answers.

## What a design has to settle

- **Which points it checks.** Password store and sandbox are there today. Candidates: whether the daemon runs, answers and
  has the app's version; the model backends; the mesh.
- **Who does the checking when the daemon is down,** which is when it is needed most.
- **Where the command lives:** in `proxd`, or as `proxenos-doctor` in the bundles. Owed `t7/18` decided against a second
  program in the AppImage, for its own case.
- **That it only looks.** It changes nothing by itself. `probe` writes a test entry to the password store and deletes it
  again; a check that does so says it.
- **What it prints may be shared** with somebody who helps. [future/0330](0330-a-way-in-the-product-to-send-a-log-or-settings-to-support.md)
  names what a log can give away.
