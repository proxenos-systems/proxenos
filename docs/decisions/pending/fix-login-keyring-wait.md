| Id | Date | Decision |
|---|---|---|
| rr-operator-3740 | 2026-12-31 | Operator: the wait for the password store goes out, although KeePassXC with a locked database can then show more unlock dialogs in one start. [§](#rr-operator-3740--more-unlock-dialogs-with-keepassxc-are-a-known-limit) |
| rr-operator-3681 | 2026-12-31 | Operator: on Linux a closed password prompt comes back 2 seconds later, as before, and a longer pause is owed as `release-readiness/t9/191`. [§](#rr-operator-3681--a-closed-password-prompt-comes-back-as-before) |
| rr-operator-3659 | 2026-12-30 | Operator: at a Linux login the daemon waits at most 10 seconds for a password store that is not there yet, and its service is restarted without a limit. [§](#rr-operator-3659--the-daemon-waits-for-the-password-store-at-a-linux-login) |

### rr-operator-3740 — more unlock dialogs with KeePassXC are a known limit

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The daemon now looks into the password store before it writes. KeePassXC with a locked database opens its unlock dialog for a look too: by its source, a person who cancels each dialog at once sees four in one start where three came before, and up to eight if a cancel falls between two looks. Nobody has seen it. Does the wait of rr-operator-3659 go out like that, or are the extra dialogs cured first?
- **Decision:** It goes out, with the extra dialogs named as a known limit. Owed `release-readiness/t9/191` keeps the cure.
- **Why:** The operator gave no reason. Shown with the question: the wait cures logins that fail today, and a person who types the password has more time for it than before; the cure is a new piece of code with a review of its own.
- **Supersedes:** none; it corrects what was shown with rr-operator-3681, that a person sees no difference. With KeePassXC that is not so.

### rr-operator-3681 — a closed password prompt comes back as before

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** On Linux the daemon asks a locked password store at every start, and the desktop shows its prompt. If a person closes it, the daemon ends with an error, the login service starts it again 2 seconds later, and the prompt comes back. rr-operator-3659 takes away the limit on restarts. Does it stay like that, does the service wait longer after such a refusal, or does it not start again?
- **Decision:** It stays as it is, and a longer pause is filed as owed `release-readiness/t9/191`.
- **Why:** The operator gave no reason. Shown with the question: systemd's own limit did not end these restarts before either, so a person sees no difference; a longer pause wants a try on a real Linux desktop; without a new start the daemon could stay off with nothing that says so.
- **Supersedes:** none

### rr-operator-3659 — the daemon waits for the password store at a Linux login

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** A daemon that a Linux login starts can come up before the password store does, and then refuses to start (owed `release-readiness/t9/178`). Does it wait for the store, and for how long? And do the service files take away systemd's limit on restarts, so that no default of a system can end them?
- **Decision:** Yes to both. The wait is at most 10 seconds, on Linux only, and only while no store answers.
- **Why:** The operator gave no reason. Shown with the question: in the one case seen the store was there after about 2 seconds; a computer without a password store hears its error 10 seconds later at every try.
- **Supersedes:** none
