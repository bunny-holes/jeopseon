# jeopseon-webauthn

What a server checks of a security key or a passkey: the two ceremonies of [WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/), making a key
and signing in with it. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_webauthn::{Asks, Assertion, Creation, Site};

let site = Site::new("https://git.example.org", "git.example.org");

// The page sent `JSON.stringify(credential.toJSON())` of a new key. Keep its `id`, `key` and `count`.
let asks = Asks { challenge: &challenge, verified: true };
let made = site.made(&Creation::from_json(&sent)?, &asks)?;

// Later somebody signs in with it. Find the key by its id, and keep the new `count`.
let assertion = Assertion::from_json(&sent)?;
let known = find(assertion.id());
let used = site.used(&assertion, &known.key, known.count, &asks)?;
```

- The challenge is thirty-two random bytes that whoever asks makes, and takes for an answer once.
- Keys sign with ES256, PS256 or RS256 (`KINDS`, for `pubKeyCredParams`).
- No attestation: a key that nobody vouches for is taken, or one that vouches for itself, which is looked at. One with certificates is refused.
- A key that was used no more often than it was known to be is refused: there may be two of it. One that does not count is taken.
- Asked for within a page of somebody else (`crossOrigin`) nothing is taken.

It is a Rust implementation written here on `p256` and `rsa`, whose types are not in its API, held to the test vectors of the specification.
It draws no random numbers, reads no clock and remembers nothing. `webauthn-rs-core` is the crate that others use for this: it keeps the state of a
ceremony to itself, takes no PS256, and brings what looks at certificates and trusted platform modules along, which a site that asks for no
attestation has no use for.

## Licence

MIT OR Apache-2.0, at your option.
