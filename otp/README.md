# jeopseon-otp

The codes an authenticator app shows, six digits that are others every thirty seconds: time-based one-time passwords (RFC 6238) of
HMAC-SHA1. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_otp::Secret;

let secret = Secret::from_base32(&kept).ok_or("no secret")?;
// Half a minute off either way, and later than the code that was taken last.
if let Some(step) = secret.takes(&written, now, 30, last) {
    // Keep `step`: a code is good once.
}
```

A new secret is any twenty random bytes: `Secret::new(bytes)`, `to_base32()` for who types it into the app, and `address(issuer, account)`
for a picture the phone reads.

It is a Rust implementation written here on `hmac` and `sha1`, held to the values of the RFC. It reads no clock and remembers nothing.

## Licence

MIT OR Apache-2.0, at your option.
