section: Changed

- **A hosted relay replaces its coordinator's endpoint after 450,000 arrivals,
  at most every 2 minutes.** Machines reconnect to the coordinator by
  themselves; slots and revocations stay. The journal says when a replacement
  waits, binds late or is off the relay.
