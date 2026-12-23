section: Security

- **On the VM tiers, proxd's log leaves out the boot lines that show a sandbox's start values.**
  Those are its environment values and its one-time code. Logs written before this are not
  cleaned: remove or shorten old ones before you share them.
