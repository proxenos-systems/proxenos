section: Fixed

- **A Windows sandbox can be stopped after Windows' VM service restarted.** Before, every such
  stop failed, and if our helper had restarted too, the sandbox was reported stopped while it
  ran on. That last case now gives an error instead. Install the helper again to get the fix.
  This does not free a sandbox that is already stuck: an administrator can end its VM with
  `hcsdiag kill` and the VM's id.
