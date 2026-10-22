section: Security

- **Seats and relays refuse a member cert that expires more than 90 days
  (plus a one-day clock-skew allowance) past their clock.** A seat whose clock
  was behind admits the member again once its clock corrects; a relay does
  not, so sync a relay's clock before it starts.
