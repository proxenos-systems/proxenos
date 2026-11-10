section: Changed

- **entitlementd deletes a subscription row 180 days after its paid period
  ends.** A row Apple never reported as ended is held for the operator. After
  a delete a lapsed root answers `unknown_root`, a resumed subscription returns
  only when the phone restores it, and old rebinds are no longer listed.
