section: Changed

- **A seat checks the member list again at every mesh request.** A removed or
  lapsed member gets no answer, SSH at `enforce = "audit"` included. The log
  has one warning per connection, and the audit log no refusal row.
