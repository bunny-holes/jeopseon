# jeopseon-charset

Tells binary from text, and guesses the encoding of text, as the Ruby gem CharlockHolmes 0.7.9 answers with ICU 78.3. A
crate of the [jeopseon](https://jeopseon.xiyo.dev) family.

```rust
use jeopseon_charset::{Detection, SCAN_LEN, detect};

match detect(&bytes, SCAN_LEN) {
    Some(Detection::Binary) => println!("binary"),
    Some(Detection::Text(guess)) => println!("{}, {} sure", guess.charset.name(), guess.confidence),
    None => println!("no encoding ICU knows"),
}
```

It is a Rust implementation of ICU's charset detector and CharlockHolmes' check for binary, ported here. It has no
dependency and needs no ICU. It does not convert text.

`tests/corpus/charlock_holmes.jsonl` has what Ruby answered for 1302 inputs, and the tests hold the crate to it.

## Licence

MIT OR Apache-2.0, at your option, with what is ported under its own: MIT for CharlockHolmes
(`LICENSE-CHARLOCK-HOLMES`), Unicode-3.0 and ICU for ICU (`LICENSE-ICU`). Together:
`(MIT OR Apache-2.0) AND MIT AND Unicode-3.0 AND ICU`. Each file ported names its origin.
