section: Changed

- **LLM Root accepts a ceremony request with a member that holds no
  capability key.** A new member's row now says whether it holds one (with
  the key's first 16 hex characters) and shows 16 characters of its
  endpoint; a request that would drop a recorded member's key is refused.
