section: Fixed

- **A managed relay that refuses a machine's voucher no longer makes it drop
  its other mesh connections every ten minutes.** They drop only when a new
  voucher could change the relay's answer, normally once a day while the relay
  refuses every one.
