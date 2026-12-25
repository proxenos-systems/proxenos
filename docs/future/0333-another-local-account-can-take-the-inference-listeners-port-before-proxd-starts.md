# future/0333 — Another local account can take the inference listener's port before proxd starts

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking on a single-user machine.
> **Trigger:** a shared, multi-account machine becoming a supported deployment.
> **Related:** [future/0179](0179-other-local-accounts-can-use-the-host-inference-listener.md)
> ("What the key does not stop"),
> [future/0331](0331-on-macos-and-linux-the-ssh-bridge-does-not-ask-who-holds-the-target-seats-ssh-port.md)
> (the same question on a seat's SSH port), `docs/user/local-endpoint.md`.

## The gap

Another account on the machine can take the port of the host inference listener
before proxd starts. Clients then send it their prompts, as before the listener had
a key, and now also the key. proxd's log shows that it could not bind. The remedy
is a new key.

## Candidate fix

Say it where the operator looks, not only in the log: when the listener could not
bind its port, Settings shows that and offers a new key. What clients have sent by
then is lost all the same; the operator learns of it sooner.
