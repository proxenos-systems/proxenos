# future/0330 — A way in the product to send a log or settings to support

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Trigger: testers other than the operator report problems, or a report needs a log that its
> sender found hard to give.

## What

Somebody who reports a problem can send us their daemon's log or their settings from inside the product. It shows them
everything first, and it sends nothing unless they say so. Today they copy the text by hand, into a public issue or an
email (rr-log-sharing-1).

## What a design has to settle

- What is shown before sending, and how somebody leaves lines out. A log names machines, network addresses, sites and
  files; a settings file can hold more.
- Where it goes, who can read it there and for how long it is kept. The data inventory in
  `docs/prds/release-readiness/README.md` gets a row before anything is sent.
- It is always started by a person. The daemon sends no log or crash data by itself, and this does not change that.

## Why deferred

For now an email address does the job.
