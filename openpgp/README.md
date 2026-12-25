# jeopseon-openpgp

What an OpenPGP public key says of itself, read from the text `gpg --armor --export` writes: its id and fingerprint, its names, its
subkeys, and when it ends. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_openpgp::{Limits, read};

for key in read(&text, Limits { text: 1 << 20, name: 1024 })? {
    println!("{} {}", key.id, key.fingerprint);
    for name in key.names.iter().filter(|name| !name.withdrawn) {
        println!("  {}", String::from_utf8_lossy(&name.text));
    }
}
```

**Nothing is proven here.** It checks no signature: a name is what a key claims for itself.

It is a Rust implementation written here of the packets of RFC 9580 and RFC 4880 that a public key is made of. `tests/keys.json` has
what gpg 2.5.24 told of keys it generated, whole and taken apart, and the tests hold the crate to it.

## Licence

MIT OR Apache-2.0, at your option. How far a text may be off around its Base64 is ported from GitLab CE (`src/armor.rs`), under MIT
(`LICENSE-GITLAB`). Together: `(MIT OR Apache-2.0) AND MIT`.
