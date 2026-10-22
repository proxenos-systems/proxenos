section: Security

- **Seats and relays refuse a member cert that expires more than 90 days
  (plus a one-day clock-skew allowance) past their clock.** A seat or relay
  whose clock was behind admits the member again once its clock corrects. A
  clock that runs ahead still refuses members as expired until a restart, so
  sync a relay's clock before it starts.
