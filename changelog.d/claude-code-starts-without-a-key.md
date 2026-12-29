section: Fixed

- **Claude Code opened in a sandbox's terminal starts on your own model without
  a key.** At its first start it asks whether you trust the folder: choose
  "Yes". A recipe of your own with very many `extra_env` entries can now be over
  the limit for a sandbox's start line; the message says what to shorten.
