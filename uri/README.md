# jeopseon-uri

URLs as Ruby programs read and write them, with what the gem Addressable 2.9.0 and Ruby's own `URI` 1.1.1 make of each.
A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_uri::{Uri, reparse};

let uri = Uri::parse("HTTP://exämple.org:80/a/../b")?.normalize()?;
assert_eq!(uri.to_string(), "http://xn--exmple-cua.org/b");
assert_eq!(reparse("HTTP://a.org:80")?, "http://a.org");
```

Of Addressable it has `parse`, `to_s`, `scheme`, `hostname`, `path`, `extname`, `fragment`, `join`, `normalize` with
Punycode, `encode` and `unescape`; of `URI`, `parse` and then `to_s`. Nothing else of the two is here. It is a Rust
implementation ported from both, for an app that must take a link as a Ruby program does. An app with links of its own
takes the crate `url`.

`tests/corpus/uri.jsonl` has what Ruby answered for 1999 texts and `join.jsonl` what it made of pairs of them, and the
tests hold the crate to both.

## Licence

MIT OR Apache-2.0, at your option, with what is ported under its own: Apache-2.0 for Addressable (`LICENSE-APACHE`),
BSD-2-Clause for Ruby's `URI` (`LICENSE-RUBY-URI`). Together: `(MIT OR Apache-2.0) AND Apache-2.0 AND BSD-2-Clause`.
Each file ported names its origin.
