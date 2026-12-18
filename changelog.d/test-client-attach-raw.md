section: Added

- **`proxenos-test-client sandbox attach --raw` runs a program with the guest
  terminal set raw before any input is sent,** so a program on the other end
  can use attach as a byte pipe. The output filter is off and the exit record
  goes to stderr; the guest needs `sh` and `stty`.
  ([#916](https://github.com/proxenos-systems/proxenos/pull/916))
