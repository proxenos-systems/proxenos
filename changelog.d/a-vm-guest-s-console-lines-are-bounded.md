section: Security

- **On the VM tiers, a guest's console can no longer make `proxd` use more and more memory, or
  end its own log early.** A console line over 16 KiB is left out, and the log says so. A line
  that is not valid text is logged, and the lines after it too.
