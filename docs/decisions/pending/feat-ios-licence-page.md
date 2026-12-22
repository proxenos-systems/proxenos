| Id | Date | Decision |
|---|---|---|
| rr-ios-licence-page-1 | 2026-12-21 | Operator: LLM Root's licence page is one long plain text, titled "Third-party licenses" in American spelling. [§](#rr-ios-licence-page-1--how-llm-roots-licence-page-looks-and-reads) |

### rr-ios-licence-page-1 — how LLM Root's licence page looks and reads

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-licence-texts-3 puts LLM Root's third-party licence texts on a page in the phone's Settings app (owed `t13/59`). May that page be one long plain text, whose lines wrap unevenly on a phone, or should it have a section per licence, which needs a new hand-written reader of the generated file? And is its title spelled "licences", as the repository spells it, or "licenses"?
- **Decision:** One long plain text, with no section per licence and no reader. American spelling: the row and the page's title are "Third-party licenses". The generated text's own header changes by the same two words, so every product's generated licence file does too. The tool's name, its paths, its comments and the licence texts do not change.
- **Why:** The operator gave no further reasons. The reason on record for the plain text is the builder's: the generated text goes in as it is, with no reader that could change it. Settings reads the page as Markdown and drops its marks, so the exact files ship in the app beside it. The header follows because it is the project's own wording on that page.
- **Supersedes:** none
