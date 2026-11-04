section: Fixed

- **Narrowing a network grant that still carries a `localhost` row works
  again.** Attenuating a grant issued before `localhost` destinations were
  refused no longer fails because of that row, as long as the narrowed grant
  keeps it unchanged; the row is still refused when it would connect. Adding or
  changing a `localhost` row is still refused.
