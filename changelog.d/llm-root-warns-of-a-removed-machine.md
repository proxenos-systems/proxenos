section: Changed

- **LLM Root warns when a machine that you removed comes back in a later request with
  the same endpoint.** It names the machine and says whether its key has changed. It
  can't warn about machines that you removed before this update, and if an older version
  of the app signs once in between, the phone forgets the endpoints and keys of the
  machines removed until then.
