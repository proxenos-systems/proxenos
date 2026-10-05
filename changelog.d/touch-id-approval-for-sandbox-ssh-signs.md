section: Added

- **A sandbox's SSH signature can wait for your Touch ID (macOS).** When a
  sandbox's agent asks this seat's own agent door to sign with a key that
  only a human-in-loop grant (an "allowance", signed on the phone) covers,
  and the sandbox may ask (its agent-brokering capability says `prompt` —
  a recipe's `--agent-approval prompt`, or the same capability supplied at
  a raw create), and a Touch ID factor is enrolled
  (`proxenos-approval enroll`), and grant enforcement is `on`, proxd now
  shows a Touch ID sheet instead of refusing. The sheet names what is being
  signed (the destination by its host key in your own `known_hosts` or pin
  store, the user or the git namespace), the sandbox and its recipe, the
  key and the allowance; a touch signs, Cancel refuses
  `approval_declined`, and no answer within `[approval] timeout_secs`
  (default 30) refuses `approval_timeout`. Each ask spends one use of a
  finite allowance, answered or not. Keys a standing grant covers sign as
  before, with no sheet, and are listed first. At `audit` nothing is
  shown: the sign proceeds and the chain records that it would have
  asked; at `off` nothing changes. A sandbox that may not ask (the default
  `deny`, or no enrolled factor, or a Linux seat) is refused
  `prompt_unavailable` for such a key, and at `on` it is now listed to it
  with the comment `proxenos: some uses may not be available to this
  sandbox; why: /run/proxenos/agent-refusal` (`… may need human approval
  …` where it can ask) so the refusal says where to look. Mounts that
  forward to another seat are unchanged.
