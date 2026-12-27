section: Fixed

- **A sandbox that ends by itself or at its time limit no longer stays listed as running
  because of one failed database write.** proxd tries that write again for about five
  minutes, and logs an error if it still fails.
