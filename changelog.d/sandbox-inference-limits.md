section: Security

- **proxd now limits how many inference requests one sandbox has open, and how
  much memory their bodies take.** The limits are 256 requests, 256 MiB of
  request bodies together, and 288 connections. One more request waits for up to
  30 seconds and then gets a 429. A connection that sends no request for two
  minutes is closed. The channel now speaks HTTP/1 only.
