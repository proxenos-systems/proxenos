section: Security

- **Local-network discovery packets can no longer make proxd or a standalone
  coordinator reserve large amounts of memory.** hickory-proto moves to 0.26.2
  (RUSTSEC-2026-0491 and four smaller parser fixes). A small crafted packet from
  the same network made the process reserve about 18 MB, by the advisory's
  figure. mDNS discovery is on by default in proxd on Linux and Windows with
  `[mesh]`, and in the coordinator on every platform; a Mac with
  `lan_discovery = true` is affected too.
