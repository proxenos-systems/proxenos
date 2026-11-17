section: Changed

- **LLM Root accepts a ceremony request with a member that holds no
  capability key.** A new member's row now says whether it holds one (with
  the key's first 16 hex characters) and shows 16 characters of its
  endpoint. A request that would drop the key of a member it keeps is
  refused. A request that removes a member and adds its endpoint back as a
  new member is not refused when the key changes: the new member's row
  warns when the key is dropped, replaced by another, or added where the
  removed member held none. A removal and a re-add in two separate requests
  are not warned.
