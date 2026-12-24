section: Fixed

- **In a Linux micro-VM sandbox the SSH agent no longer stops answering after 32
  uses.** The end of what a program sends now reaches the host and its
  destination there: before, a program that ended its input and waited for the
  answer could wait for ever.
