section: Changed

- **A coordinator now limits the size of a directory entry.** An entry may be
  up to 1,024 bytes and name up to 16 services. A larger one is refused, and
  the member's earlier entry stays.
