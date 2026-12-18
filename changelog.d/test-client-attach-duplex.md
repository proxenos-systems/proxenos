section: Fixed

- **`proxenos-test-client sandbox attach` keeps reading the program's output
  while it sends input**, so the client no longer stalls itself when a program
  echoes its input back.
  ([#925](https://github.com/proxenos-systems/proxenos/pull/925))
