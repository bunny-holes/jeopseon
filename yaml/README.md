# jeopseon-yaml

YAML 1.1 as Ruby reads and writes it: what `YAML.safe_load` and `to_yaml` of Psych 5.1.2 on libyaml 0.2.5 give, down to
the quotes, the line breaks and the error messages. A crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_yaml::{Options, read, write};

let value = read("a: yes\nb: 1:30\n", &Options::new())?;
assert_eq!(value.inspect(), r#"{"a"=>true, "b"=>5400}"#);
assert_eq!(write(&value)?, "---\na: true\nb: 5400\n");
```

It is for an app that must read a file as a Ruby program does. It is not a reader of YAML 1.2. A text is a claim:
`Options` bounds the size and depth it grows to, with aliases counted each time.

It wraps [`libyaml-safer`](https://crates.io/crates/libyaml-safer), libyaml's scanner and parser in safe Rust, under a
Rust implementation of Psych's rules and libyaml's emitter written here. No C library, no Ruby. The crate's
documentation says what it does not read or write.

`tests/corpus/psych.jsonl` has what Ruby answered for 1712 texts, and the tests hold the crate to it.

## Licence

MIT OR Apache-2.0, at your option, and MIT for what is ported from Psych (`LICENSE-PSYCH`) and libyaml
(`LICENSE-LIBYAML`): `(MIT OR Apache-2.0) AND MIT`. Each file ported names its origin.
