section: Security

- **Seats refuse a member cert that expires more than 91 days past their
  clock** (90 days plus a 1-day clock-skew allowance), naming the clock as the
  likely fault. A seat whose clock was behind admits the member again once the
  clock corrects.
