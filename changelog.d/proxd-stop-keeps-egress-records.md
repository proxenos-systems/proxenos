section: Fixed

- **Stopping proxd no longer loses the record of how a sandbox's open network
  connections ended.** proxd waits up to 2 seconds for these records. A plain
  connection now closes when the stop begins, up to 30 seconds earlier than
  before.
