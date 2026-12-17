section: Security

- **A voucher token over 4096 characters is refused before it is decoded.** Paid
  relays and seats both check the cap, so an oversized token costs no decode.
