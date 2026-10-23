# proxenos-piv-card

The PIV commands a YubiKey approval factor sends and the PC/SC transport they
travel on (gortyn/phase-7). 7.2a wrote them inside the Linux helper
`proxenos-factor`; 7.2b split them out so the Mac helper's FFI
(`macos/proxenos-factor-ffi`) reads the card with the same code.

- **`apdu`**: pure functions over bytes. Each command APDU's builder (SELECT
  PIV, GET SERIAL, GET METADATA, ATTEST, GET DATA f9, VERIFY, GENERAL
  AUTHENTICATE, GET RESPONSE) and bounded parsers for the responses. A length
  past its buffer, a tag nested too deep or a field of the wrong size is
  `None`, never a panic. The `yubikey` crate is not used.
- **`card`**: the transport seams (`Transmit`, `Card`, `Cards`), `exchange`
  (`61xx` chaining, bounded in bytes and rounds) and serial pinning
  (`open_pinned`: only Yubico readers are queried, and a token whose serial
  differs is sent SELECT PIV + GET SERIAL only). The PC/SC implementer,
  `pcsc_cards`, is built on Linux (pcsc-lite) and macOS (PCSC.framework,
  which needs no entitlement: 7.0, G4). Windows has none.
- **`rig`** (feature `rig`, tests only): the exchanges 7.0 recorded off real
  tokens (`tests/vectors/recorded-7.0.json`), replayed as scripted cards with
  a fake clock advanced by each exchange's measured time.

No `unsafe`: the FFI is `pcsc-sys`'s. On Linux the crate needs pcsc-lite's
development files to build (README, "Building from source"), so the
self-hosted `linux` lane excludes it beside `proxenos-factor`, and CI's
hosted `factor-helper` job builds and tests both.
