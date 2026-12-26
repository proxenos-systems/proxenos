| Id | Date | Decision |
|---|---|---|
| rr-operator-share-listing-1 | 2026-12-25 | Operator: a shared folder's listing on the Firecracker tier leaves out a file whose name is not valid UTF-8 and gives the others, with one warning per share; and it lists a file that the host does not let proxd look at. [§](#rr-operator-share-listing-1--a-file-name-that-a-shared-folder-cannot-give) |

### rr-operator-share-listing-1 — a file name that a shared folder cannot give

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** On Linux a shared folder reaches the micro-VM over 9P2000.L, which has no way to send a file name that is not valid UTF-8. One such file made every listing of its folder fail in the sandbox. Leave that file out, show its name with replacement characters, or keep the error? Asked on 2026-12-26: one file that the host does not let proxd look at made the listing fail too. List it, so that only using it fails?
- **Decision:** Leave it out and give the others. proxd warns once per share, without the name. The warning, the changelog entry and the sentence in `docs/architecture/sandboxing.md` are worded as shown. On 2026-12-26: yes, list such a file. A folder that holds a name of more than 255 bytes still cannot be listed there; that stays a known limit.
- **Why:** The reason shown: the folder can be used, and the log says that something is missing. With replacement characters the shown name would not open, and two files could get the same name. For the second question: one such file made its whole folder unlistable.
- **Supersedes:** none
