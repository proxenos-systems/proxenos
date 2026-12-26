section: Security

- **proxd no longer stores a new sandbox's literal environment variables in its database.**
  A recipe's extra environment is one source of them. Sandboxes from before this version
  keep theirs in the database, and a recipe still keeps what you type.
