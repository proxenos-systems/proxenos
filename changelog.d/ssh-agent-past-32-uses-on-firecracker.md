section: Fixed

- **In a Linux micro-VM sandbox the SSH agent no longer stops answering after 32
  uses.** The end of what a program sends now reaches the host and its
  destination there: before, a program that ended its input on an outgoing
  connection and waited for the answer could wait for ever. A program that sends
  one inference request and ends its input while it runs ends that request, as on
  macOS; before, the request ran on. A recipe's environment has 23 bytes less room on the
  kernel command line of such a sandbox.
