section: Changed

- **A recipe launch whose client goes away before its sandbox create begins
  no longer creates it.** This covers both the direct and the job launch: the
  launch stops and revokes the grants it minted. A create already under way
  (or one the client leaves just as it begins) still finishes; destroy that
  sandbox by hand.
