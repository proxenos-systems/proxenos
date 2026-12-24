section: Fixed

- **On Windows, proxd no longer forgets a VM that a failed sandbox create left
  behind.** It asked the VM helper service three times to stop that VM and then gave
  up. Now it goes on asking until the service confirms the stop or proxd ends.
