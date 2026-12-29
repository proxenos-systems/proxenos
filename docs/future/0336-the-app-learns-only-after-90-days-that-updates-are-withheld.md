# future/0336 — The app learns only after 90 days that updates are being withheld

> **Status:** Open
> **Kind:** hardening
> **Blocking:** None.
> **Trigger:** a key can be kept, and used every week, outside GitHub; or a withheld update is seen.
> **Related:** `owed/release-readiness/t13/61`, `docs/architecture/invariants.md` ("Updater trust model"),
> `docs/build/updater.md`

## The gap

`latest.json` is unsigned and has no expiry. Whoever serves it can go on serving an old one, and the app's check then
finds no newer version. They cannot make the app install anything that the release key did not sign.

A release carries its own date, and the app says so once that date is more than 90 days ago
(`owed/release-readiness/t13/61`). That needs no key and no network, but it says nothing in the first 90 days, and it
trusts the computer's clock.

## Candidate fix (not designed)

A second key signs, every week, a short statement of which release is current and until when. The app checks it at each
update check, and says so when it is missing or has run out. A user who checks for updates would then see a withheld one
after about three weeks.

It is worth its cost only if the key is kept outside GitHub. A key in the repository's own secrets would fall together
with the release that it speaks for. So the work is mostly in the running of it: where the key is, what signs each week,
who is told when that stops, and how the key is replaced. A statement that has run out must never block the app.
