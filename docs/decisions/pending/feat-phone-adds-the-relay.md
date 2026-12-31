| Id | Date | Decision |
|---|---|---|
| rr-operator-3544 | 2026-12-29 | Operator: LLM Root Beta adds the managed relay and its coordinator to a mesh, with the words, the guard script's clause and the two specs' texts as shown; from that build on, tester builds refuse a request file that adds a machine or changes keys. [§](#rr-operator-3544--llm-root-beta-adds-the-managed-relay) |
| rr-operator-3600 | 2026-12-30 | Operator: five texts of the relay add say more: what the relay and a second service get, a pointer for a machine that waits, and two error messages; the phone keeps one more small file. [§](#rr-operator-3600--what-the-relay-adds-pages-say-more) |
| rr-operator-3608 | 2026-12-30 | Operator: the texts on what a relay gets say what the code sends: no ids of removed machines, but the kinds of service that each machine offers. [§](#rr-operator-3608--what-a-relay-gets-as-the-code-sends-it) |
| rr-operator-3614 | 2026-12-30 | Operator: when the phone holds a signed grant set, the review of a new list made on the phone names it, because that list does not contain it; two join steps, the testers' notice and a closed phase document say more. [§](#rr-operator-3614--a-new-list-does-not-bring-an-older-grant-set) |
| rr-operator-3629 | 2026-12-30 | Partly superseded by rr-operator-3665. Operator: the phone apps' privacy file names one kind of system call that needs a stated reason, file timestamps, with Apple's reason C617.1, for files inside the app's own container. It supersedes rr-operator-3156 as far as this entry goes; what the file declares about collected data stays. |
| rr-operator-3644 | 2026-12-30 | Operator: if the phone's record holds a grant set that it signed, the review of a new list made on the phone says that the list contains none, and names no file; the step that starts the daemon after the two files or the pasted text begins with what to do if `proxd join` asks for something else. [§](#rr-operator-3644--the-review-names-no-grant-set-file) |

### rr-operator-3544 — LLM Root Beta adds the managed relay

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3600, rr-operator-3608 and rr-operator-3614
- **Question:** The phone can add the built-in relay and its coordinator to a mesh with one signature. Which words do the screens, the guide, the invariants and the mesh rule get? Which exact lines does `ios/tools/assert-bounded-egress.sh` get for the file that holds the relay's address, and may its own test show that they fire? What is the join file's name? Does the refusal that rr-operator-3354 put off start with this build? Does the beta app offer a way to add another relay?
- **Decision:** The texts are approved with the words that the operator chose: the managed relay, and "Managed relay" as the one name of its coordinator in the list of machines. The clause pins the relay's name, address, region and coordinator id, in this order and in the beta build alone; five planted faults in the script's own test show that it fires. The join file is `mesh-join-<list number>-<date>-<time>.txt`, a permanent form. The refusal starts in exactly the builds that can add the relay, today the beta build. The beta app offers no way to add another relay for now. The production app names no relay while it offers no access to one, and still takes a file.
- **Why:** What was shown: pictures of each screen, the clause line by line beside a smaller edit that would not say which address the file holds, and the old and new texts of the specs side by side.
- **Supersedes:** rr-compose-q6-1 (in part: the constant is in the beta build only, and the manual way is left out there for now)

### rr-operator-3600 — what the relay add's pages say more

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3608
- **Question:** The page before the review left out some of what goes to the relay, and that a second service exists. A machine that was in the mesh before the relay and still waits for its join code had no steps on "Connect your machines". Two error messages did not say what to do next, or were new. The phone also has to note which machines the mesh had before the relay, which the plan had left out. Are the five texts right, and may the phone keep that note?
- **Decision:** Yes to all, letter for letter. The page gives the names and addresses of all relays in the mesh, and names the second service with what it gets. It also gave the ids of removed machines; that was not true, and rr-operator-3608 took it out before the change was published. The note holds random ids alone, no name and no secret; the app sends it nowhere, and a backup of the phone holds it too.
- **Why:** What was shown: each old text beside the new one, and what the note is for: "Connect your machines" is shown only to people who had machines before.
- **Supersedes:** rr-operator-3544, as far as the page's first paragraph on data and the message on an unreadable list go

### rr-operator-3608 — what a relay gets, as the code sends it

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** The page before the review said that the relay also gets the ids of removed machines. A list signed on the phone holds none: a removed machine is left out. Both the page and the notice for beta testers left out that each machine tells the relay which kinds of service it offers to the others. The notice also left out when the daily pass ends, and to which machines a machine has sent data through the relay. May both texts say what the code sends, and may the page say which of these things the relay uses to check that a machine was approved?
- **Decision:** Yes, word for word: the page's paragraph on what the relay gets and the sentence below it, and the end of the row "The relay's memory" in `docs/beta/README.md`. Both say that the relay learns that a machine serves AI models, not which ones.
- **Why:** What was shown: each old text beside the new one, and that every other statement of the page had been held against the code.
- **Supersedes:** rr-operator-3600, as far as the page's paragraph on what the relay gets goes; rr-operator-3544, as far as the sentence below that paragraph goes

### rr-operator-3614 — a new list does not bring an older grant set

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3644
- **Question:** The review of a new list says that it does not matter if the list before it never reached the machines. That is true for the list of members, not for a grant set that was signed with an earlier list: the new list does not contain it, so a permission that was just taken back could stay in force. May the review say so, and only on a phone that holds such a file? May three other texts say what they left out: that `proxd join` can ask for something else first, that a tester's first list can name no machine of theirs, and that one app now has a relay's name built in?
- **Decision:** Yes to all four, word for word. The approved sentence stays, and a second text below it names the list and the file. Both steps on the relay's pages that start the daemon begin with what to do if `proxd join` asks for something else. The row on the first member list in `docs/beta/README.md` gets one sentence, and byzantion/phase-1 a dated note.
- **Why:** What was shown: the fault, each old text beside the new one, and the other way, one longer sentence for everybody, which would tell people without grants about a file that they do not have. The phone cannot see what reached the machines, so the line can appear again at a later list.
- **Supersedes:** rr-operator-3544, as far as the two sentences that start the daemon go

### rr-operator-3644 — the review names no grant-set file

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** The second text in the review of a new list named the newest grant set that the phone found, and its list. Three ways to find that set each named one that had been replaced already, in some state of the phone. May the text say the same without a file name or a number? And may the step that starts the daemon after the two files or the pasted text begin with the sentence that the steps on the relay's pages have?
- **Decision:** Yes to both, word for word. The text now says that the new list contains no grant set, and that the file of the newest one goes to a machine if none got it. It appears if the phone's record holds a grant set that it signed. In "Finish on", the step that starts the daemon after the two files or the pasted text begins with what to do if `proxd join` asks for something else first.
- **Why:** What was shown: cases in which the text could name a grant set that had been replaced, the new text word for word, and its price: a person has to know which file is the newest. For the two older join texts, the sentence that goes in front of them. The operator gave no reason.
- **Supersedes:** rr-operator-3614, as far as the text that names the list and the file goes; rr-operator-3354, as far as the step on config.toml in "Finish on" goes, its later form for a mesh with a relay included
