section: Security

- **A relay entry with an invisible or non-ASCII character is refused before
  it is composed, shown or signed.** Its address must be in canonical spelling,
  with a host that is a DNS name or an IPv4 address, and its name and region
  lowercase ASCII. A repeated name or address is refused too, the same way on
  the phone, in the app and at signing; each refusal names the entry by its
  position. ASCII look-alikes (`fsnl` for `fsn1`) still pass: read an added
  relay row carefully.
