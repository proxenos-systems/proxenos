section: Fixed

- **A credential handle's expiry is compared as a time.** Before, a use within the same second as
  the expiry could be judged wrongly, by less than one second.
