section: Fixed

- **A sandbox's open network connections now end with it.** An established
  connection closes at the latest 5 seconds after proxd has seen the sandbox end.
  On Windows, proxd notices a virtual machine that stops by itself only at the
  sandbox's time limit or when the sandbox is destroyed.
