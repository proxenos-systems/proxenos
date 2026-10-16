# future/0305 — pinentry-gnome3's gcr-prompter holds the PIN outside the helper's crash hardening

> **Status:** Open
> **Kind:** hardening
> **Severity:** minor
> **Blocking:** Not a release gate. The Linux YubiKey helper keeps the PIN
> out of any core file for itself and for every prompt program it starts:
> it is non-dumpable, and it sets a core limit of one byte (0 where the
> inherited hard limit is 0; the PRD's data inventory, note 1, Exception 1)
> and a zero core-dump filter, which a prompt it execs inherits (the kernel
> aborts a piped core at the one-byte limit; the gortyn/phase-7 code security review's S1,
> amended by the GPT-6 Astra pass's A1). pinentry-gnome3 is the one prompt in
> the helper's discovery order that does not read the PIN in its own process:
> it hands the dialog to gcr-prompter, which the D-Bus session bus starts,
> not the helper, so gcr-prompter inherits neither setting. If gcr-prompter
> crashes while it holds the PIN, the desktop's crash handler receives its
> core. systemd-coredump drops it below a page of core limit, but
> gcr-prompter's limit is the session's, not the helper's. A handler that
> ignores the limit (Apport, per its source) keeps the full core in
> `/var/crash`. The helper reaches pinentry-gnome3 only when none of the five
> askpass paths ahead of it in `PROMPT_PATHS` exists.
> **Trigger:** (1) a seat whose crash handler is Apport (an Ubuntu desktop)
> becomes a supported or tested Linux approval seat; (2) the phase that
> changes the prompt discovery order or adds a prompt program; (3) a
> reported gcr-prompter crash with a PIN in flight.
> **Related:** `docs/prds/gortyn/phase-7-code-security-review.md` (S1;
> §Addendum: the GPT-6 Astra cross-model pass, A1); `docs/prds/gortyn/phase-7-yubikey-approval.md`
> (§Data inventory, the PIN row; P7-7's S1 amendment; P7-11, the discovery
> order); `crates/proxenos-factor/src/prompt.rs` (`PROMPT_PATHS`);
> `crates/proxenos-factor/src/main.rs` (`harden()`); the operator's ruling of
> 2026-10-16 (this case is a future item, not a fix in gortyn/phase-7).

## What is known

- **Measured on odin** (2026-10-16 09:49:28Z, kernel 7.2.9-201.fc44,
  systemd 259, `core_pattern` piping to systemd-coredump): a child that a
  non-dumpable stand-in helper execs is dumpable again. At a core limit of 0
  the kernel streamed its full core to systemd-coredump, which logged it and
  kept nothing. At {1,1} the kernel aborted the core before any handler ran
  ("RLIMIT_CORE is set to 1, aborting core"). A `coredump_filter` write after
  `PR_SET_DUMPABLE 0` fails `EACCES`. Evidence: the security review record's
  §Addendum: the GPT-6 Astra cross-model pass.
- **By source, not measured:**
  - pinentry-gnome3 copies the PIN from gcr's prompt (pinentry 15b7e8aa,
    `pinentry-gnome3.c:325`), and gcr-prompter is D-Bus-activated.
  - Apport stores the core whatever the core limit (apport 81be06ba,
    `data/apport:1054-1059`).
  - A host whose hard core limit is 0, a neighbouring case (the data
    inventory's note 1, Exception 1): there the helper keeps the limit at 0
    (the operator's ruling of 2026-10-16), so a prompt it execs is covered
    by the zero `coredump_filter` alone. The kernel still pipes the core,
    with no memory mappings but with its notes, the registers (vector
    registers included), and a handler that ignores the limit, such as
    Apport, can store it. Whether an 8-byte PIN can sit whole in those
    registers is not known. proxd warns once, at startup or at its first
    ask, where the prompt can run (enforcement `on`, a YubiKey enrolled).
- **Ruled out by source:**
  - seahorse's askpass (`/usr/libexec/seahorse/ssh-askpass`, fifth in the
    order) draws its own in-process dialog (GNOME/seahorse 05bba755:
    `ssh/seahorse-ssh-askpass.vala:82` → `common/passphrase-prompt.vala:28`,
    an `Adw.AlertDialog`).
  - ksshaskpass stores nothing for the helper's prompt line: it matches none
    of the identifier patterns that enable its keychain.
- **Not known:** which crash handler a stock Ubuntu desktop runs today
  (apport or systemd-coredump), and whether whoopsie uploads a stored core
  without asking.
  Also not known: whether a prompt's own crash handler keeps PIN bytes.
  ksshaskpass is a KDE program, and its KCrash handler can start DrKonqi,
  which may attach a debugger and keep a backtrace on a host without
  systemd-coredump. That is a second capture path, not a core dump.

## Candidate fixes

1. **Prefer, or require, a prompt that reads the PIN in its own process.**
   Drop pinentry-gnome3 from `PROMPT_PATHS`, or move it after pinentry-qt.
   With no other prompt installed, dropping it turns approval off on that
   seat (`helper_unavailable` before `ready`). Reordering keeps approval on
   but still reaches gcr-prompter when pinentry-gnome3 is the only prompt.
   Discovery order is P7-11's stated order, so this changes the PRD.
2. **Refuse or warn only where it bites.** At helper start, when
   `core_pattern` pipes to Apport and the resolved prompt is
   pinentry-gnome3, refuse before `ready`, or WARN once in proxd's log.
   Brittle: it reads a host setting the user can change after the check.
3. **A prompt the helper owns.** A small in-process prompt (the Mac
   helper's shape), so no program outside the helper's hardening ever holds
   the PIN. This is the structural fix and a new GUI component.
4. **User-side mitigation, no code** (a 7.4 runbook line): on a GNOME
   desktop whose crash handler is Apport, install an askpass (Debian and
   Ubuntu: `ssh-askpass-gnome`, assumed to provide `/usr/bin/ssh-askpass`)
   so discovery stops before pinentry-gnome3.

## What it must keep

- The prompt shows the whole sheet line (G10). pinentry-qt refused a
  2,048-byte line, so a reorder must keep the Assuan line limit's handling.
- Discovery is never `PATH`, an environment variable or a config file
  (P7-11).
- A hardening failure refuses before `ready`, nothing spent (S1, the
  operator's 2026-10-15 ruling; A1's filter write, 2026-10-16).
